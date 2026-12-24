/* Clipboard polling + capture (port of poll()/snapshotCurrent()/
 * applyToClipboard() from src/main.js). */
use std::time::Duration;

use arboard::Clipboard;
use tauri::{AppHandle, Manager};

use crate::state::{self, SharedState, POLL_MS, SELF_WRITE_GUARD_MS};
use crate::store::{self, Item};

pub const MAX_IMAGE_DIM: u32 = 1200;

/// Spawn the background polling thread (600 ms cadence, v1 parity).
pub fn spawn_poller(app: AppHandle) {
    std::thread::spawn(move || {
        let mut clipboard = Clipboard::new().ok();
        loop {
            std::thread::sleep(Duration::from_millis(POLL_MS));
            if clipboard.is_none() {
                clipboard = Clipboard::new().ok();
                continue;
            }
            let state = app.state::<SharedState>();
            capture(&app, state.inner(), clipboard.as_mut().unwrap(), false);
        }
    });
}

/// Force a single capture pass, ignoring pause + self-write guard.
pub fn poll_force(app: &AppHandle) {
    let Ok(mut clipboard) = Clipboard::new() else {
        return;
    };
    let state = app.state::<SharedState>();
    capture(app, state.inner(), &mut clipboard, true);
}

fn capture(app: &AppHandle, state: &SharedState, clipboard: &mut Clipboard, force: bool) {
    if !force {
        let st = state::get(state);
        if st.settings.get().capture_paused {
            return;
        }
        if state::now_ms() - st.last_write_at < SELF_WRITE_GUARD_MS {
            return;
        }
    }

    // Images take precedence over text (v1 parity).
    if let Ok(img) = clipboard.get_image() {
        let png = encode_image(&img);
        if png.is_empty() {
            return;
        }
        let h = store::hash_bytes(&png);
        let changed = {
            let mut st = state::get(state);
            if !force && h == st.last_image_hash {
                false
            } else {
                st.last_image_hash = h;
                st.last_text = String::new();
                st.store.add_image(&png);
                true
            }
        };
        if changed {
            crate::broadcast(app);
        }
        return;
    }

    if let Ok(text) = clipboard.get_text() {
        if text.is_empty() {
            return;
        }
        let ignored = {
            let mut st = state::get(state);
            if !force && text == st.last_text {
                return;
            }
            st.last_text = text.clone();
            st.last_image_hash = String::new();
            !force && is_ignored(&text, &st.settings.get().ignore_patterns)
        };
        if ignored {
            return;
        }
        let mut st = state::get(state);
        st.store.add_text(&text);
        drop(st);
        crate::broadcast(app);
    }
}

/// Seed the poller's "last seen" state from the current clipboard so startup
/// doesn't immediately capture whatever is already there (v1 parity).
pub fn snapshot_current(state: &SharedState) {
    let Ok(mut c) = Clipboard::new() else {
        return;
    };
    if let Ok(img) = c.get_image() {
        let png = encode_image(&img);
        if !png.is_empty() {
            let mut st = state::get(state);
            st.last_image_hash = store::hash_bytes(&png);
            st.last_text = String::new();
        }
        return;
    }
    if let Ok(text) = c.get_text() {
        let mut st = state::get(state);
        st.last_text = text;
    }
}

/// Put an item's value on the clipboard (copy / paste / tray-recent).
pub fn apply_to_clipboard(item: &Item, state: &SharedState) -> bool {
    let mut st = state::get(state);
    st.last_write_at = state::now_ms();
    if item.item_type == "text" {
        let Some(text) = item.text.clone() else {
            return false;
        };
        st.last_text = text.clone();
        st.last_image_hash = String::new();
        return Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok();
    }
    if item.item_type == "image" {
        let Some(file) = item.image_file.clone() else {
            return false;
        };
        let Ok(img) = image::open(&file) else {
            return false;
        };
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let Ok(mut c) = Clipboard::new() else {
            return false;
        };
        if c.set_image(arboard::ImageData {
            width: w,
            height: h,
            bytes: std::borrow::Cow::Owned(rgba.into_raw()),
        })
        .is_err()
        {
            return false;
        }
        // Re-hash from what actually landed so the poller doesn't treat the
        // re-encoded image as a new capture (v1 parity).
        if let Ok(read_back) = c.get_image() {
            let png = encode_image(&read_back);
            if !png.is_empty() {
                st.last_image_hash = store::hash_bytes(&png);
            }
        }
        st.last_text = String::new();
        return true;
    }
    false
}

/// Downscale to MAX_IMAGE_DIM and encode as PNG (v1 parity: resize + toPNG).
pub fn encode_image(img: &arboard::ImageData<'_>) -> Vec<u8> {
    use image::{imageops::FilterType, DynamicImage, ImageFormat, RgbaImage};
    let Some(rgba) = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.to_vec())
    else {
        return Vec::new();
    };
    let dyn_img = DynamicImage::ImageRgba8(rgba);
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let scaled = if w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        let scale = MAX_IMAGE_DIM as f64 / w.max(h) as f64;
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        dyn_img.resize_exact(nw, nh, FilterType::Lanczos3)
    } else {
        dyn_img
    };
    let mut cursor = std::io::Cursor::new(Vec::new());
    match scaled.write_to(&mut cursor, ImageFormat::Png) {
        Ok(()) => cursor.into_inner(),
        Err(_) => Vec::new(),
    }
}

fn is_ignored(text: &str, patterns: &[String]) -> bool {
    for p in patterns {
        if let Ok(re) = regex::RegexBuilder::new(p).case_insensitive(true).build() {
            if re.is_match(text) {
                return true;
            }
        }
    }
    false
}