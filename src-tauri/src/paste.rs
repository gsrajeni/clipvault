/* Focus restore + paste keystroke, native per platform (replaces the
 * PowerShell/osascript spawning of src/main.js). */

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, SetForegroundWindow, ShowWindow, SHOW_WINDOW_CMD,
    };

    const VK_CONTROL: u16 = 0x11;
    const VK_V: u16 = 0x56;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const SW_RESTORE: i32 = 9;

    #[derive(Clone)]
    pub struct ForegroundTarget(isize);

    pub fn get_foreground() -> Option<ForegroundTarget> {
        unsafe {
            let h = GetForegroundWindow();
            let n = h.0 as isize;
            if n != 0 {
                Some(ForegroundTarget(n))
            } else {
                None
            }
        }
    }

    pub fn is_foreground(target: &ForegroundTarget) -> bool {
        get_foreground().map(|cur| cur.0 == target.0).unwrap_or(false)
    }

    pub fn restore_foreground(target: &ForegroundTarget) {
        unsafe {
            let h = HWND(target.0 as *mut std::ffi::c_void);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SHOW_WINDOW_CMD(SW_RESTORE));
            }
            let _ = SetForegroundWindow(h);
        }
    }

    pub fn is_accessibility_trusted() -> bool {
        true
    }

    pub fn request_accessibility_permission() -> bool {
        true
    }

    pub fn open_accessibility_settings() {}

    pub fn send_paste_keystroke() -> bool {
        unsafe {
            let mut inputs: Vec<INPUT> = Vec::new();
            push_key(&mut inputs, VK_CONTROL, false);
            push_key(&mut inputs, VK_V, false);
            push_key(&mut inputs, VK_V, true);
            push_key(&mut inputs, VK_CONTROL, true);
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) > 0
        }
    }

    unsafe fn push_key(inputs: &mut Vec<INPUT>, vk: u16, up: bool) {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(if up { KEYEVENTF_KEYUP } else { 0 }),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::process::Command;
    use std::time::Duration;

    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::string::CFString;
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use objc2::rc::Retained;
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

    const KEY_V: CGKeyCode = 9; // 'v'

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    }

    /// Holds the retained NSRunningApplication directly rather than a PID,
    /// because modern macOS returns `processIdentifier == -1` for sandboxed
    /// Apple system apps (TextEdit, Notes, Safari, etc.).
    #[derive(Clone)]
    pub struct ForegroundTarget(Retained<NSRunningApplication>);

    // Apple docs: NSRunningApplication is thread-safe.
    unsafe impl Send for ForegroundTarget {}
    unsafe impl Sync for ForegroundTarget {}

    /// Return the currently frontmost application, skipping ClipVault itself.
    pub fn get_foreground() -> Option<ForegroundTarget> {
        let ws = NSWorkspace::sharedWorkspace();
        let front = ws.frontmostApplication()?;
        let me = NSRunningApplication::currentApplication();
        if front == me {
            return None;
        }
        Some(ForegroundTarget(front))
    }

    pub fn is_foreground(target: &ForegroundTarget) -> bool {
        target.0.isActive()
    }

    pub fn restore_foreground(target: &ForegroundTarget) {
        #[allow(deprecated)]
        let opts = NSApplicationActivationOptions::ActivateAllWindows
            | NSApplicationActivationOptions::ActivateIgnoringOtherApps;
        let ok = target.0.activateWithOptions(opts);
        let name = target
            .0
            .localizedName()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "<unknown>".to_string());
        crate::log::dlog(&format!("restoreForeground app={} ok={}", name, ok));
    }

    pub fn is_accessibility_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    /// Trigger the native macOS Accessibility trust prompt (adds ClipVault to
    /// Privacy & Security -> Accessibility) and return current trust status.
    pub fn request_accessibility_permission() -> bool {
        let key = CFString::new("AXTrustedCheckOptionPrompt");
        let val = CFBoolean::true_value();
        let dict = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), val.as_CFType())]);
        unsafe { AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef()) }
    }

    pub fn open_accessibility_settings() {
        let _ = Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }

    pub fn send_paste_keystroke() -> bool {
        if !is_accessibility_trusted() {
            crate::log::dlog("sendPaste skipped: accessibility not trusted");
            return false;
        }
        // Use Private source state so physically-held modifiers (e.g. Shift
        // still releasing after Cmd+Shift+V) do not leak into our Cmd+V event.
        let Ok(source) = CGEventSource::new(CGEventSourceStateID::Private) else {
            crate::log::dlog("sendPaste failed: CGEventSource::new");
            return false;
        };
        let Ok(down) = CGEvent::new_keyboard_event(source.clone(), KEY_V, true) else {
            return false;
        };
        down.set_flags(CGEventFlags::CGEventFlagCommand);
        down.post(CGEventTapLocation::HID);

        std::thread::sleep(Duration::from_millis(12));

        let Ok(up) = CGEvent::new_keyboard_event(source, KEY_V, false) else {
            return false;
        };
        up.set_flags(CGEventFlags::CGEventFlagCommand);
        up.post(CGEventTapLocation::HID);
        crate::log::dlog("sendPaste posted Cmd+V");
        true
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod stub {
    #[derive(Clone)]
    pub struct ForegroundTarget;

    pub fn get_foreground() -> Option<ForegroundTarget> {
        None
    }
    pub fn is_foreground(_target: &ForegroundTarget) -> bool {
        false
    }
    pub fn restore_foreground(_target: &ForegroundTarget) {}
    pub fn is_accessibility_trusted() -> bool {
        true
    }
    pub fn request_accessibility_permission() -> bool {
        true
    }
    pub fn open_accessibility_settings() {}
    pub fn send_paste_keystroke() -> bool {
        false
    }
}

#[cfg(windows)]
use win as platform;
#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(not(any(windows, target_os = "macos")))]
use stub as platform;

pub use platform::ForegroundTarget;

pub fn get_foreground() -> Option<ForegroundTarget> {
    platform::get_foreground()
}

#[allow(dead_code)]
pub fn is_foreground(target: &ForegroundTarget) -> bool {
    platform::is_foreground(target)
}

pub fn restore_foreground(target: &ForegroundTarget) {
    platform::restore_foreground(target)
}

pub fn is_accessibility_trusted() -> bool {
    platform::is_accessibility_trusted()
}

pub fn request_accessibility_permission() -> bool {
    platform::request_accessibility_permission()
}

pub fn open_accessibility_settings() {
    platform::open_accessibility_settings()
}

pub fn send_paste_keystroke() -> bool {
    platform::send_paste_keystroke()
}
