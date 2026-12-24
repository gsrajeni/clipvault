/* One-time migration of v1 (Electron) user data from %APPDATA%\ClipVault.
 * v1 stored history.json, settings.json and images/ in the productName folder;
 * v2 uses the identifier-based app data dir. Copy once, on first v2 launch,
 * rewriting image file paths from the old images dir to the new one. */
use std::fs;
use std::path::Path;

use crate::log::dlog;

pub fn run(app_data: &Path) {
    if app_data.join("history.json").exists() {
        return;
    }
    let old = {
        #[cfg(windows)]
        {
            let Some(appdata) = std::env::var_os("APPDATA") else {
                return;
            };
            std::path::PathBuf::from(appdata).join("ClipVault")
        }
        #[cfg(target_os = "macos")]
        {
            let Some(home) = std::env::var_os("HOME") else {
                return;
            };
            std::path::PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("ClipVault")
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            return;
        }
    };
    if !old.join("history.json").exists() && !old.join("settings.json").exists() {
        return;
    }
    let _ = fs::create_dir_all(app_data);

    // history.json: copy, then remap imageFile paths (v1 stored file:// URLs
    // pointing at %APPDATA%\ClipVault\images).
    let old_history = old.join("history.json");
    if old_history.exists() {
        let mut migrated = false;
        if let Ok(raw) = fs::read_to_string(&old_history) {
            if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(arr) = value.as_array_mut() {
                    let old_prefix = plain(&old.join("images"));
                    let new_prefix = plain(&app_data.join("images"));
                    for item in arr.iter_mut() {
                        let Some(f) = item
                            .get("imageFile")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                        else {
                            continue;
                        };
                        let mut p = crate::store::normalize_image_file(&f);
                        if p.len() >= old_prefix.len()
                            && p[..old_prefix.len()].eq_ignore_ascii_case(&old_prefix)
                        {
                            p = format!("{}{}", new_prefix, &p[old_prefix.len()..]);
                        }
                        if let Some(slot) = item.get_mut("imageFile") {
                            *slot = serde_json::Value::String(p);
                        }
                    }
                }
                if let Ok(json) = serde_json::to_string(&value) {
                    migrated = fs::write(app_data.join("history.json"), json).is_ok();
                }
            }
        }
        // Fall back to a raw copy if the JSON round-trip failed.
        if !migrated {
            let _ = fs::copy(&old_history, app_data.join("history.json"));
        }
    }

    copy_if_exists(&old.join("settings.json"), &app_data.join("settings.json"));
    copy_tree(&old.join("images"), &app_data.join("images"));
    dlog(&format!("migrated v1 data from {}", old.display()));
}

fn plain(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn copy_if_exists(from: &Path, to: &Path) {
    if from.exists() {
        let _ = fs::copy(from, to);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    if !from.is_dir() {
        return;
    }
    let _ = fs::create_dir_all(to);
    if let Ok(entries) = fs::read_dir(from) {
        for e in entries.flatten() {
            let p = e.path();
            let dest = to.join(e.file_name());
            if p.is_dir() {
                copy_tree(&p, &dest);
            } else {
                let _ = fs::copy(&p, &dest);
            }
        }
    }
}