/* IPC commands (port of registerIpc() in src/main.js). Command names map to
 * the renderer bridge: history_list <- 'history:list', etc. */
use tauri::{AppHandle, Manager, State};

use crate::settings::Settings;
use crate::state::{self, SharedState};
use crate::store::Item;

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
pub fn history_paste(app: AppHandle, state: State<'_, SharedState>, id: String) -> bool {
    crate::log::dlog(&format!("paste IPC id={}", id));
    let (item, hwnd) = {
        let st = state::get(&*state);
        (
            st.store.list().into_iter().find(|i| i.id == id),
            st.last_fg_hwnd,
        )
    };
    let Some(item) = item else {
        crate::log::dlog("paste IPC item not found");
        return false;
    };
    let ok = crate::clipboard::apply_to_clipboard(&item, &*state);
    crate::hide_after_copy(&app);
    crate::auto_paste(app, hwnd);
    ok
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
    state::get(&*state).store.clear();
    crate::broadcast(&app);
    true
}

#[tauri::command]
pub fn history_capture_now(app: AppHandle) -> Vec<Item> {
    let state = app.state::<SharedState>();
    crate::clipboard::snapshot_current(&*state);
    drop(state);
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
pub fn history_export(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let path = app
        .dialog()
        .file()
        .set_title("Export history")
        .set_file_name("clipvault-export.json")
        .add_filter("JSON", &["json"])
        .blocking_save_file()?
        .into_path()
        .ok()?;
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
pub fn history_import(app: AppHandle) -> Option<usize> {
    use tauri_plugin_dialog::DialogExt;
    let path = app
        .dialog()
        .file()
        .set_title("Import history")
        .add_filter("JSON", &["json"])
        .blocking_pick_file()?
        .into_path()
        .ok()?;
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