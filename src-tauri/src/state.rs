/* Shared application state (replaces the module-level globals of src/main.js). */
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::tray::TrayIcon;

use crate::paste::ForegroundTarget;
use crate::settings::SettingsStore;
use crate::store::Store;

pub const POLL_MS: u64 = 600;
pub const SELF_WRITE_GUARD_MS: u128 = 1200;
pub const SHOW_GRACE_MS: u128 = 400;

pub struct Inner {
    pub settings: SettingsStore,
    pub store: Store,
    /// Foreground window/app before the palette opened (Win32 HWND / macOS NSRunningApplication).
    pub last_fg: Option<ForegroundTarget>,
    pub shown_at: u128,
    pub last_write_at: u128,
    pub last_text: String,
    pub last_image_hash: String,
    pub quitting: bool,
    /// True while a native file dialog (import/export) is open so Focused(false)
    /// does not auto-hide the palette behind it.
    pub dialog_open: bool,
    /// Whether we already triggered the macOS Accessibility prompt in this session.
    pub prompted_accessibility: bool,
    /// Normalized (Tauri-syntax) hotkey currently registered.
    pub current_hotkey: String,
    pub tray: Option<TrayIcon>,
}

pub type SharedState = Mutex<Inner>;

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn now_i64() -> i64 {
    now_ms() as i64
}

/// Lock that survives a poisoned mutex (a panic in one command must not brick the app).
pub fn get(state: &SharedState) -> std::sync::MutexGuard<'_, Inner> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
