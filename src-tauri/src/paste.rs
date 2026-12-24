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

    pub fn get_foreground_hwnd() -> Option<isize> {
        unsafe {
            let h = GetForegroundWindow();
            let n = h.0 as isize;
            if n != 0 {
                Some(n)
            } else {
                None
            }
        }
    }

    pub fn restore_foreground(hwnd: isize) {
        unsafe {
            let h = HWND(hwnd as *mut std::ffi::c_void);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SHOW_WINDOW_CMD(SW_RESTORE));
            }
            let _ = SetForegroundWindow(h);
        }
    }

    pub fn send_paste_keystroke() {
        unsafe {
            let mut inputs: Vec<INPUT> = Vec::new();
            push_key(&mut inputs, VK_CONTROL, false);
            push_key(&mut inputs, VK_V, false);
            push_key(&mut inputs, VK_V, true);
            push_key(&mut inputs, VK_CONTROL, true);
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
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
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    const KEY_V: CGKeyCode = 9; // 'v'

    pub fn get_foreground_hwnd() -> Option<isize> {
        None
    }

    pub fn restore_foreground(_hwnd: isize) {}

    pub fn send_paste_keystroke() {
        for down in [true, false] {
            let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else {
                return;
            };
            if let Ok(event) = CGEvent::new_keyboard_event(source, KEY_V, down) {
                event.set_flags(CGEventFlags::CGEventFlagCommand);
                event.post(CGEventTapLocation::HID);
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod stub {
    pub fn get_foreground_hwnd() -> Option<isize> {
        None
    }
    pub fn restore_foreground(_hwnd: isize) {}
    pub fn send_paste_keystroke() {}
}

#[cfg(windows)]
use win as platform;
#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(not(any(windows, target_os = "macos")))]
use stub as platform;

pub fn get_foreground_hwnd() -> Option<isize> {
    platform::get_foreground_hwnd()
}

pub fn restore_foreground(hwnd: isize) {
    platform::restore_foreground(hwnd)
}

pub fn send_paste_keystroke() {
    platform::send_paste_keystroke()
}