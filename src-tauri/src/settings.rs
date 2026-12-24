/* Persisted user settings (port of src/settings.js). */
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub capture_paused: bool,
    pub ignore_patterns: Vec<String>,
    pub sensitive_blur: bool,
    pub max_age_days: i64,
    pub hotkey: String,
    pub always_on_top: bool,
    pub sort: String,
    pub filter: String,
    pub regex_search: bool,
    pub run_at_startup: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            capture_paused: false,
            ignore_patterns: Vec::new(),
            sensitive_blur: true,
            max_age_days: 0,
            hotkey: "CommandOrControl+Shift+V".to_string(),
            always_on_top: true,
            sort: "newest".to_string(),
            filter: "all".to_string(),
            regex_search: false,
            run_at_startup: true,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SettingsPatch {
    capture_paused: Option<bool>,
    ignore_patterns: Option<Vec<String>>,
    sensitive_blur: Option<bool>,
    max_age_days: Option<i64>,
    hotkey: Option<String>,
    always_on_top: Option<bool>,
    sort: Option<String>,
    filter: Option<String>,
    regex_search: Option<bool>,
    run_at_startup: Option<bool>,
}

pub struct SettingsStore {
    pub data: Settings,
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let mut store = Self {
            data: Settings::default(),
            path: path.clone(),
        };
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Settings>(&raw) {
                store.data = parsed;
            }
        }
        store
    }

    pub fn get(&self) -> Settings {
        self.data.clone()
    }

    pub fn set_patch(&mut self, patch: &serde_json::Value) -> Settings {
        if let Ok(p) = serde_json::from_value::<SettingsPatch>(patch.clone()) {
            let d = &mut self.data;
            if let Some(v) = p.capture_paused { d.capture_paused = v; }
            if let Some(v) = p.ignore_patterns { d.ignore_patterns = v; }
            if let Some(v) = p.sensitive_blur { d.sensitive_blur = v; }
            if let Some(v) = p.max_age_days { d.max_age_days = v; }
            if let Some(v) = p.hotkey { d.hotkey = v; }
            if let Some(v) = p.always_on_top { d.always_on_top = v; }
            if let Some(v) = p.sort { d.sort = v; }
            if let Some(v) = p.filter { d.filter = v; }
            if let Some(v) = p.regex_search { d.regex_search = v; }
            if let Some(v) = p.run_at_startup { d.run_at_startup = v; }
        }
        self.save();
        self.data.clone()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.data) {
            let _ = fs::write(&self.path, json);
        }
    }
}

/// Map an Electron-style accelerator ("CommandOrControl+Shift+V") to the Tauri
/// shortcut syntax ("CmdOrCtrl+Shift+V"). Unknown tokens pass through.
pub fn normalize_hotkey(s: &str) -> String {
    s.split('+')
        .map(|raw| {
            let t = raw.trim();
            match t.to_lowercase().as_str() {
                "commandorcontrol" | "cmdorctrl" => "CmdOrCtrl".to_string(),
                "command" | "cmd" => "Cmd".to_string(),
                "control" | "ctrl" => "Ctrl".to_string(),
                "alt" | "option" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                "super" | "win" | "meta" => "Super".to_string(),
                // Main keys: capitalize the first letter ("delete" -> "Delete").
                // global-hotkey parses case-insensitively; this is cosmetic.
                _ => {
                    let mut c = t.chars();
                    match c.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cv-settings-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn defaults_match_v1() {
        let s = Settings::default();
        assert!(!s.capture_paused);
        assert!(s.ignore_patterns.is_empty());
        assert!(s.sensitive_blur);
        assert_eq!(s.max_age_days, 0);
        assert_eq!(s.hotkey, "CommandOrControl+Shift+V");
        assert!(s.always_on_top);
        assert_eq!(s.sort, "newest");
        assert_eq!(s.filter, "all");
        assert!(!s.regex_search);
        assert!(s.run_at_startup);
    }

    #[test]
    fn partial_file_merges_with_defaults() {
        let dir = tmp("partial");
        fs::write(dir.join("settings.json"), r#"{"capturePaused": true}"#).unwrap();
        let s = SettingsStore::new(&dir);
        assert!(s.get().capture_paused);
        assert_eq!(s.get().hotkey, "CommandOrControl+Shift+V");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_merges_and_persists() {
        let dir = tmp("patch");
        let mut s = SettingsStore::new(&dir);
        let next = s.set_patch(&serde_json::json!({ "capturePaused": true, "maxAgeDays": 7, "runAtStartup": false }));
        assert!(next.capture_paused);
        assert_eq!(next.max_age_days, 7);
        assert_eq!(next.filter, "all");
        assert!(!next.run_at_startup);
        let reloaded = SettingsStore::new(&dir);
        assert!(reloaded.get().capture_paused);
        assert_eq!(reloaded.get().max_age_days, 7);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_normalization() {
        assert_eq!(normalize_hotkey("CommandOrControl+Shift+V"), "CmdOrCtrl+Shift+V");
        assert_eq!(normalize_hotkey("ctrl+alt+delete"), "Ctrl+Alt+Delete");
        assert_eq!(normalize_hotkey("CmdOrCtrl+Shift+V"), "CmdOrCtrl+Shift+V");
        assert_eq!(normalize_hotkey("Command+K"), "Cmd+K");
        assert_eq!(normalize_hotkey("Option+Shift+V"), "Alt+Shift+V");
        assert_eq!(normalize_hotkey("Meta+V"), "Super+V");
    }
}
