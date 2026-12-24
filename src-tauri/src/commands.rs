/* IPC commands (port of registerIpc() in src/main.js). Command names map to
 * the renderer bridge: history_list <- 'history:list', etc. */
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::settings::Settings;
use crate::state::{self, SharedState};
use crate::store::Item;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteResult {
    pub ok: bool,
    pub pasted: bool,
    pub needs_accessibility: bool,
}

/// Ensures `dialog_open` is always reset when an async file dialog completes.
struct DialogGuard {
    app: AppHandle,
}

impl DialogGuard {
    fn enter(app: &AppHandle) -> Self {
        let state = app.state::<SharedState>();
        state::get(&*state).dialog_open = true;
        Self { app: app.clone() }
    }
}

impl Drop for DialogGuard {
    fn drop(&mut self) {
        let state = self.app.state::<SharedState>();
        state::get(&*state).dialog_open = false;
        drop(state);
        if let Some(win) = self.app.get_webview_window("main") {
            if win.is_visible().unwrap_or(false) {
                let _ = win.set_focus();
            }
        }
    }
}

#[tauri::command]
pub fn history_list(state: State<'_, SharedState>) -> Vec<Item> {
    state::get(&*state).store.list()
}

/// Copy only: puts the value on the clipboard, hides the palette.
#[tauri::command]
pub fn history_copy(app: AppHandle, state: State<'_, SharedState>, id: String) -> bool {
    let item = state::get(&*state)
        .store
        .list()
        .into_iter()
        .find(|i| i.id == id);
    let Some(item) = item else {
        return false;
    };
    let ok = crate::clipboard::apply_to_clipboard(&item, &*state);
    crate::hide_after_copy(&app);
    ok
}

/// Paste: copies the value AND sends a paste keystroke back to the app that
/// had focus, so it lands in the field you were typing in.
#[tauri::command]
pub fn history_paste(app: AppHandle, state: State<'_, SharedState>, id: String) -> PasteResult {
    crate::log::dlog(&format!("paste IPC id={}", id));
    let (item, fg) = {
        let st = state::get(&*state);
        (
            st.store.list().into_iter().find(|i| i.id == id),
            st.last_fg.clone(),
        )
    };
    let Some(item) = item else {
        crate::log::dlog("paste IPC item not found");
        return PasteResult {
            ok: false,
            pasted: false,
            needs_accessibility: false,
        };
    };
    let ok = crate::clipboard::apply_to_clipboard(&item, &*state);
    if !ok {
        return PasteResult {
            ok: false,
            pasted: false,
            needs_accessibility: false,
        };
    }
    if !crate::paste::is_accessibility_trusted() {
        let should_prompt = {
            let mut st = state::get(&*state);
            if !st.prompted_accessibility {
                st.prompted_accessibility = true;
                true
            } else {
                false
            }
        };
        if should_prompt {
            crate::paste::request_accessibility_permission();
        }
        return PasteResult {
            ok: true,
            pasted: false,
            needs_accessibility: true,
        };
    }
    crate::auto_paste(app, fg);
    PasteResult {
        ok: true,
        pasted: true,
        needs_accessibility: false,
    }
}

#[tauri::command]
pub fn history_remove(app: AppHandle, state: State<'_, SharedState>, id: String) -> bool {
    let ok = state::get(&*state).store.remove(&id);
    crate::broadcast(&app);
    ok
}

#[tauri::command]
pub fn history_pin(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
    pinned: bool,
) -> bool {
    let ok = state::get(&*state).store.set_pinned(&id, pinned);
    crate::broadcast(&app);
    ok
}

#[tauri::command]
pub fn history_sensitive(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
    sensitive: bool,
) -> bool {
    let ok = state::get(&*state).store.set_sensitive(&id, sensitive);
    crate::broadcast(&app);
    ok
}

#[tauri::command]
pub fn history_clear(app: AppHandle, state: State<'_, SharedState>) -> bool {
    {
        let mut st = state::get(&*state);
        st.store.clear();
        st.last_text.clear();
        st.last_image_hash.clear();
    }
    crate::broadcast(&app);
    true
}

#[tauri::command]
pub fn history_capture_now(app: AppHandle) -> Vec<Item> {
    crate::clipboard::poll_force(&app);
    let state = app.state::<SharedState>();
    let items = state::get(&*state).store.list();
    items
}

#[tauri::command]
pub fn history_edit(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
    text: String,
) -> Option<Item> {
    let it = state::get(&*state).store.edit(&id, &text);
    crate::broadcast(&app);
    it
}

#[tauri::command]
pub fn history_undo(app: AppHandle, state: State<'_, SharedState>) -> Option<Item> {
    let it = state::get(&*state).store.undo();
    crate::broadcast(&app);
    it
}

#[tauri::command]
pub async fn history_export(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let _guard = DialogGuard::enter(&app);
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("Export history")
        .set_file_name("clipvault-export.json")
        .add_filter("JSON", &["json"])
        .save_file(move |file_path| {
            let _ = tx.send(file_path);
        });
    let file_path = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .ok()
        .flatten()?;
    let path = file_path.into_path().ok()?;
    let items = {
        let state = app.state::<SharedState>();
        let items = state::get(&*state).store.list();
        items
    };
    let json = serde_json::to_string_pretty(&items).ok()?;
    std::fs::write(&path, json).ok()?;
    Some(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn history_import(app: AppHandle) -> Option<usize> {
    use tauri_plugin_dialog::DialogExt;
    let _guard = DialogGuard::enter(&app);
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("Import history")
        .add_filter("JSON", &["json"])
        .pick_file(move |file_path| {
            let _ = tx.send(file_path);
        });
    let file_path = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .ok()
        .flatten()?;
    let path = file_path.into_path().ok()?;
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Some(0);
    };
    let Ok(arr) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Some(0);
    };
    let n = {
        let state = app.state::<SharedState>();
        let n = state::get(&*state).store.import_items(&arr);
        n
    };
    crate::broadcast(&app);
    Some(n)
}

#[tauri::command]
pub fn settings_get(state: State<'_, SharedState>) -> Settings {
    state::get(&*state).settings.get()
}

#[tauri::command]
pub fn settings_set(
    app: AppHandle,
    state: State<'_, SharedState>,
    patch: serde_json::Value,
) -> Settings {
    let prev_hotkey = state::get(&*state).settings.get().hotkey;
    let next = state::get(&*state).settings.set_patch(&patch);
    if next.hotkey != prev_hotkey {
        crate::register_hotkey(&app, &next.hotkey);
    }
    if patch.get("maxAgeDays").is_some() {
        state::get(&*state).store.purge_expired(next.max_age_days);
    }
    if patch.get("capturePaused").is_some() {
        crate::tray::update_tray_menu(&app, &*state);
    }
    if patch.get("alwaysOnTop").is_some() {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_always_on_top(next.always_on_top);
        }
    }
    if patch.get("runAtStartup").is_some() {
        crate::autostart::apply(next.run_at_startup);
    }
    crate::broadcast(&app);
    crate::broadcast_settings(&app);
    next
}

#[tauri::command]
pub fn app_platform() -> &'static str {
    #[cfg(windows)]
    {
        "win32"
    }
    #[cfg(target_os = "macos")]
    {
        "darwin"
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        "linux"
    }
}

#[tauri::command]
pub fn window_hide(app: AppHandle) {
    crate::hide_palette(&app);
}

#[tauri::command]
pub fn accessibility_status() -> bool {
    crate::paste::is_accessibility_trusted()
}

#[tauri::command]
pub fn accessibility_request() -> bool {
    let trusted = crate::paste::request_accessibility_permission();
    if !trusted {
        crate::paste::open_accessibility_settings();
    }
    trusted
}
