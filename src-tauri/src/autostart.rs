/* Launch-at-login support.
 * - Windows: HKCU\...\Run value pointing at the executable.
 * - macOS:   ~/Library/LaunchAgents LaunchAgent with RunAtLoad.
 * Debug builds never touch the real registration. */

pub fn apply(enable: bool) -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        return win::apply(enable);
    }
    #[cfg(target_os = "macos")]
    {
        return mac::apply(enable);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = enable;
        false
    }
}

#[cfg(target_os = "windows")]
mod win {
    use windows::core::w;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPEN_CREATE_OPTIONS, RegCloseKey,
        RegCreateKeyExW, RegDeleteValueW, RegSetKeyValueW,
    };

    const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const VALUE: PCWSTR = w!("ClipVault");
    const REG_SZ: u32 = 1;

    pub fn apply(enable: bool) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        unsafe {
            let mut hkey = HKEY::default();
            let rc = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                0,
                None,
                REG_OPEN_CREATE_OPTIONS(0),
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            if rc != ERROR_SUCCESS {
                return false;
            }
            let ok = if enable {
                let path = format!("\"{}\"", exe.to_string_lossy());
                let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
                let rc = RegSetKeyValueW(
                    hkey,
                    None,
                    VALUE,
                    REG_SZ,
                    Some(wide.as_ptr() as *const std::ffi::c_void),
                    (wide.len() * std::mem::size_of::<u16>()) as u32,
                );
                rc == ERROR_SUCCESS
            } else {
                let rc = RegDeleteValueW(hkey, VALUE);
                rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND
            };
            let _ = RegCloseKey(hkey);
            ok
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::process::Command;

    const LABEL: &str = "com.clipvault.app";

    fn agent_path() -> Option<std::path::PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            std::path::PathBuf::from(home)
                .join("Library")
                .join("LaunchAgents")
                .join(format!("{LABEL}.plist")),
        )
    }

    fn uid() -> Option<String> {
        let out = Command::new("id").arg("-u").output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    pub fn apply(enable: bool) -> bool {
        let Some(path) = agent_path() else {
            return false;
        };
        if enable {
            let Ok(exe) = std::env::current_exe() else {
                return false;
            };
            let exe = xml_escape(&exe.to_string_lossy());
            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
            );
            if let Some(parent) = path.parent() {
                if std::fs::create_dir_all(parent).is_err() {
                    return false;
                }
            }
            // Only rewrite if missing or changed. Do NOT call `launchctl bootstrap`
            // here: with RunAtLoad=true that spawns a duplicate instance immediately
            // while ClipVault is already running. launchd loads ~/Library/LaunchAgents
            // automatically at login.
            let unchanged = std::fs::read_to_string(&path)
                .map(|existing| existing == plist)
                .unwrap_or(false);
            if !unchanged && std::fs::write(&path, plist).is_err() {
                return false;
            }
            true
        } else {
            if let Some(uid) = uid() {
                let _ = Command::new("launchctl")
                    .args(["bootout", &format!("gui/{uid}/{LABEL}")])
                    .status();
            }
            let _ = std::fs::remove_file(&path);
            true
        }
    }
}