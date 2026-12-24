/* System tray icon + dynamic menu (port of createTray()/updateTrayMenu()). */
use std::sync::atomic::{AtomicU64, Ordering};

use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::{self, SharedState};

/// Windows fires tray `Click` on both button-down and button-up (macOS may
/// report either state); collapse the pair into one toggle per physical click.
static LAST_TRAY_TOGGLE_MS: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "macos")]
fn mac_tray_template_icon() -> Option<tauri::image::Image<'static>> {
    const PNG: &[u8] = include_bytes!("../../assets/trayTemplate.png");
    let img = image::load_from_memory(PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(tauri::image::Image::new_owned(img.into_raw(), w, h))
}

pub fn create(app: &AppHandle, state: &SharedState) -> tauri::Result<()> {
    let menu = build_menu(app, state)?;
    let app_for_click = app.clone();
    let mut builder = TrayIconBuilder::new()
        .tooltip("ClipVault — clipboard history")
        .menu(&menu)
        .show_menu_on_left_click(false);
    #[cfg(target_os = "macos")]
    {
        if let Some(icon) = mac_tray_template_icon() {
            builder = builder.icon_templated(icon);
        } else if let Some(icon) = app.default_window_icon() {
            builder = builder.icon_templated(icon.clone());
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
    }
    let tray = builder
        .on_tray_icon_event(move |_tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                let now = crate::state::now_ms() as u64;
                let last = LAST_TRAY_TOGGLE_MS.load(Ordering::Relaxed);
                if now.saturating_sub(last) < 300 {
                    return;
                }
                LAST_TRAY_TOGGLE_MS.store(now, Ordering::Relaxed);
                crate::toggle_window(&app_for_click);
            }
        })
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .build(app)?;
    state::get(state).tray = Some(tray);
    Ok(())
}

fn handle_menu_event(app: &AppHandle, id: &str) {
    match id {
        "pause" => {
            let state = app.state::<SharedState>();
            {
                let mut st = state::get(&*state);
                let paused = st.settings.get().capture_paused;
                st.settings
                    .set_patch(&serde_json::json!({ "capturePaused": !paused }));
            }
            update_tray_menu(app, &*state);
            drop(state);
            crate::broadcast_settings(app);
        }
        "show_hide" => crate::toggle_window(app),
        "toggle_startup" => {
            let state = app.state::<SharedState>();
            let next = {
                let mut st = state::get(&*state);
                let cur = st.settings.get().run_at_startup;
                st.settings
                    .set_patch(&serde_json::json!({ "runAtStartup": !cur }));
                st.settings.get().run_at_startup
            };
            crate::autostart::apply(next);
            update_tray_menu(app, &*state);
            drop(state);
            crate::broadcast(app);
            crate::broadcast_settings(app);
        }
        "capture" => {
            crate::clipboard::poll_force(app);
        }
        "clear" => {
            let state = app.state::<SharedState>();
            {
                let mut st = state::get(&*state);
                st.store.clear();
                st.last_text.clear();
                st.last_image_hash.clear();
            }
            drop(state);
            crate::broadcast(app);
        }
        "quit" => {
            let state = app.state::<SharedState>();
            state::get(&*state).quitting = true;
            drop(state);
            app.exit(0);
        }
        other => {
            if let Some(idx) = other.strip_prefix("recent:") {
                if let Ok(n) = idx.parse::<usize>() {
                    let live_fg = crate::paste::get_foreground();
                    let state = app.state::<SharedState>();
                    let (item, fg) = {
                        let st = state::get(&*state);
                        (
                            st.store
                                .list()
                                .into_iter()
                                .filter(|i| i.item_type == "text")
                                .nth(n),
                            live_fg.or_else(|| st.last_fg.clone()),
                        )
                    };
                    drop(state);
                    if let Some(item) = item {
                        let state = app.state::<SharedState>();
                        let ok = crate::clipboard::apply_to_clipboard(&item, &*state);
                        if ok && !crate::paste::is_accessibility_trusted() {
                            let should_prompt = {
                                let mut st = state::get(&*state);
                                if !st.prompted_accessibility {
                                    st.prompted_accessibility = true;
                                    true
                                } else {
                                    false
                                }
                            };
                            drop(state);
                            if should_prompt {
                                crate::paste::request_accessibility_permission();
                            }
                            return;
                        }
                        drop(state);
                        if ok {
                            crate::auto_paste(app.clone(), fg);
                        }
                    }
                }
            }
        }
    }
}

pub fn build_menu(app: &AppHandle, state: &SharedState) -> tauri::Result<Menu<tauri::Wry>> {
    let (paused, startup_on, recent) = {
        let st = state::get(state);
        (
            st.settings.get().capture_paused,
            st.settings.get().run_at_startup,
            st.store
                .list()
                .into_iter()
                .filter(|i| i.item_type == "text")
                .take(5)
                .map(|i| collapse_ws(i.text.as_deref().unwrap_or("")))
                .collect::<Vec<_>>(),
        )
    };

    let pause_label = if paused { "Resume capture" } else { "Pause capture" };
    let pause = MenuItem::with_id(app, "pause", pause_label, true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let show = MenuItem::with_id(app, "show_hide", "Show / Hide", true, None::<&str>)?;
    let capture =
        MenuItem::with_id(app, "capture", "Capture current clipboard", true, None::<&str>)?;
    let clear = MenuItem::with_id(app, "clear", "Clear history", true, None::<&str>)?;
    let startup_item = CheckMenuItem::with_id(
        app,
        "toggle_startup",
        "Run at startup",
        true,
        startup_on,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit ClipVault", true, None::<&str>)?;

    let mut recent_items = Vec::new();
    let mut submenu = None;
    let mut sep3 = None;
    if !recent.is_empty() {
        let sub = Submenu::new(app, "Recent", true)?;
        for (i, label) in recent.iter().enumerate() {
            recent_items.push(MenuItem::with_id(
                app,
                format!("recent:{}", i),
                label.as_str(),
                true,
                None::<&str>,
            )?);
        }
        let mut refs: Vec<&dyn IsMenuItem<tauri::Wry>> = Vec::new();
        for item in &recent_items {
            refs.push(item);
        }
        sub.append_items(&refs)?;
        submenu = Some(sub);
        sep3 = Some(PredefinedMenuItem::separator(app)?);
    }

    let mut items: Vec<&dyn IsMenuItem<tauri::Wry>> = Vec::new();
    items.push(&pause);
    items.push(&sep1);
    if let Some(s) = &submenu {
        items.push(s);
    }
    if let Some(s) = &sep3 {
        items.push(s);
    }
    items.push(&show);
    items.push(&capture);
    items.push(&clear);
    items.push(&startup_item);
    items.push(&sep2);
    items.push(&quit);
    Menu::with_items(app, &items)
}

pub fn update_tray_menu(app: &AppHandle, state: &SharedState) {
    let tray = state::get(state).tray.clone();
    let Some(tray) = tray else {
        return;
    };
    if let Ok(menu) = build_menu(app, state) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// v1 parity: collapse whitespace, cap the label at 40 chars.
fn collapse_ws(s: &str) -> String {
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(40).collect()
}
