/* ClipVault v2 — Tauri port of the Electron main process (src/main.js).
 * - Background clipboard capture (text + images) via lightweight polling.
 * - Global shortcut (Ctrl/Cmd+Shift+V) toggles the palette.
 * - Tray icon + menu; window hides instead of closing. */
mod autostart;
mod clipboard;
mod commands;
mod log;
mod migrate;
mod paste;
mod settings;
mod state;
mod store;
mod tray;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WindowEvent};

use state::SharedState;

/// Set during setup so window-event handlers (which only get &Window) can
/// reach the app state.
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::history_list,
            commands::history_copy,
            commands::history_paste,
            commands::history_remove,
            commands::history_pin,
            commands::history_sensitive,
            commands::history_clear,
            commands::history_capture_now,
            commands::history_edit,
            commands::history_undo,
            commands::history_export,
            commands::history_import,
            commands::settings_get,
            commands::settings_set,
            commands::app_platform,
        ])
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            migrate::run(&dir);

            let settings = settings::SettingsStore::new(&dir);
            let store = store::Store::new(&dir);
            app.manage(Mutex::new(state::Inner {
                settings,
                store,
                last_fg_hwnd: None,
                shown_at: 0,
                last_write_at: 0,
                last_text: String::new(),
                last_image_hash: String::new(),
                quitting: false,
                current_hotkey: String::new(),
                tray: None,
            }));

            let app_handle = app.handle().clone();
            let _ = APP_HANDLE.set(app_handle.clone());
            let state = app.state::<SharedState>();
            {
                let max_age = state::get(&*state).settings.get().max_age_days;
                state::get(&*state).store.purge_expired(max_age);
                crate::clipboard::snapshot_current(&*state);
            }

            tray::create(&app_handle, &*state)?;

            let hotkey = state::get(&*state).settings.get().hotkey;
            let run_at_startup = state::get(&*state).settings.get().run_at_startup;
            drop(state);

            register_hotkey(&app_handle, &hotkey);
            // Re-assert the saved launch-at-login choice on every start so a
            // first install with the default-on setting registers immediately.
            autostart::apply(run_at_startup);
            clipboard::spawn_poller(app_handle);
            Ok(())
        })
        .on_window_event(|win, event| {
            let Some(app) = APP_HANDLE.get() else {
                return;
            };
            match event {
                WindowEvent::Focused(false) => {
                    // Quick-palette auto-hide when focus leaves entirely (v1
                    // parity), but never in the instant after we show it.
                    let state = app.state::<SharedState>();
                    let shown_at = state::get(&*state).shown_at;
                    let visible = win.is_visible().unwrap_or(false);
                    if visible && state::now_ms() - shown_at >= state::SHOW_GRACE_MS {
                        let _ = win.hide();
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    // Closing hides to tray instead of quitting (v1 parity).
                    let state = app.state::<SharedState>();
                    let quitting = state::get(&*state).quitting;
                    if !quitting {
                        api.prevent_close();
                        let _ = win.hide();
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Push the current history to the renderer + refresh the tray menu.
pub fn broadcast(app: &AppHandle) {
    let items = {
        let state = app.state::<SharedState>();
        let items = state::get(&*state).store.list();
        items
    };
    let _ = app.emit("history:update", &items);
    let state = app.state::<SharedState>();
    tray::update_tray_menu(app, &*state);
}

pub fn register_hotkey(app: &AppHandle, hotkey: &str) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let normalized = settings::normalize_hotkey(hotkey);
    let manager = app.global_shortcut();
    let prev = {
        let state = app.state::<SharedState>();
        let prev = state::get(&*state).current_hotkey.clone();
        prev
    };
    if !prev.is_empty() {
        let _ = manager.unregister(prev.as_str());
    }
    match manager.on_shortcut(normalized.as_str(), |_app, _sc, event| {
        if matches!(event.state, ShortcutState::Pressed) {
            toggle_window(_app);
        }
    }) {
        Ok(()) => {
            let state = app.state::<SharedState>();
            state::get(&*state).current_hotkey = normalized.clone();
            log::dlog(&format!("registerHotkey accel={} ok=true", normalized));
        }
        Err(e) => {
            log::dlog(&format!(
                "registerHotkey accel={} ok=false err={}",
                normalized, e
            ));
        }
    }
}

pub fn toggle_window(app: &AppHandle) {
    log::dlog("toggleWindow called");
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let state = app.state::<SharedState>();
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }
    // Remember the window that had focus so we can return to it on paste.
    #[cfg(windows)]
    {
        let hwnd = paste::get_foreground_hwnd();
        state::get(&*state).last_fg_hwnd = hwnd;
    }
    let on_top = state::get(&*state).settings.get().always_on_top;
    let _ = win.set_always_on_top(on_top);
    position_near_cursor(&win);
    state::get(&*state).shown_at = state::now_ms();
    let _ = win.show();
    let _ = win.set_focus();
}

/// Place the palette just below the cursor, clamped to the monitor (v1 parity).
pub fn position_near_cursor(win: &WebviewWindow) {
    let Ok(cursor) = win.cursor_position() else {
        return;
    };
    let Ok(Some(monitor)) = win.monitor_from_point(cursor.x, cursor.y) else {
        return;
    };
    let Ok(size) = win.outer_size() else {
        return;
    };
    let mp = monitor.position();
    let ms = monitor.size();
    let mut nx = cursor.x as i32 - (size.width as i32 / 2);
    let mut ny = cursor.y as i32 + 24;
    nx = clamp(nx, mp.x, mp.x + ms.width as i32 - size.width as i32);
    ny = clamp(ny, mp.y, mp.y + ms.height as i32 - size.height as i32);
    let _ = win.set_position(tauri::PhysicalPosition::new(nx, ny));
}

fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo {
        return lo;
    }
    v.clamp(lo, hi)
}

/// Give the clipboard write a tick to land, then tuck the palette away.
pub fn hide_after_copy(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        if let Some(win) = app.get_webview_window("main") {
            if win.is_visible().unwrap_or(false) {
                let _ = win.hide();
            }
        }
    });
}

/// Wait until the palette is hidden and focus has returned to the previous
/// app, then send the paste keystroke (v1 timings: 120ms + 250ms).
pub fn auto_paste(app: AppHandle, hwnd: Option<isize>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(win) = app.get_webview_window("main") {
            if win.is_visible().unwrap_or(false) {
                let _ = win.hide();
            }
        }
        if let Some(h) = hwnd {
            paste::restore_foreground(h);
        }
        std::thread::sleep(Duration::from_millis(250));
        paste::send_paste_keystroke();
    });
}