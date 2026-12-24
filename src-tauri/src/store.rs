/* Persistent, deduplicated clipboard history (port of src/store.js).
 * - Text and image entries, newest first; pinned entries survive eviction.
 * - Images are written to disk (appdata/images) and referenced by plain path;
 *   the renderer bridge converts them to Tauri asset URLs. */
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub const MAX_ITEMS: usize = 200;      // overall cap (pinned excluded)
pub const MAX_IMAGE_ITEMS: usize = 30; // cap for image entries

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub hash: String,
    pub created_at: i64,
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_file: Option<String>,
}

pub fn hash_text(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

pub fn hash_bytes(buf: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(buf);
    let hex = format!("{:x}", h.finalize());
    hex.chars().take(32).collect()
}

pub fn uid() -> String {
    use rand::RngCore;
    let mut buf = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut buf);
    format!(
        "{}-{:02x}{:02x}{:02x}{:02x}",
        base36(crate::state::now_ms()),
        buf[0],
        buf[1],
        buf[2],
        buf[3]
    )
}

fn base36(n: u128) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    let mut n = n;
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Repair legacy imageFile values (v1 wrote file:// URLs, sometimes doubly
/// encoded) into a plain filesystem path.
pub fn normalize_image_file(raw: &str) -> String {
    let mut s = raw.to_string();
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("file://") {
        s = s[7..].to_string();
    }
    s = s.replace('\\', "/");
    s = percent_decode(&s);
    // '/C:/x' -> 'C:/x'
    let b = s.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        s = s[1..].to_string();
    }
    s
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct Store {
    items: Vec<Item>,
    undo_stack: Vec<Item>,
    #[allow(dead_code)]
    dir: std::path::PathBuf,
    images_dir: std::path::PathBuf,
    file_path: std::path::PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        let images_dir = dir.join("images");
        let _ = fs::create_dir_all(&images_dir);
        let mut store = Self {
            items: Vec::new(),
            undo_stack: Vec::new(),
            dir: dir.to_path_buf(),
            images_dir,
            file_path: dir.join("history.json"),
        };
        store.load();
        store
    }

    fn load(&mut self) {
        let Ok(raw) = fs::read_to_string(&self.file_path) else {
            return;
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let Some(arr) = data.as_array() else { return };
        let mut items = Vec::new();
        for v in arr {
            if let Ok(mut item) = serde_json::from_value::<Item>(v.clone()) {
                if item.id.is_empty() {
                    continue;
                }
                if item.item_type == "image" {
                    if let Some(f) = item.image_file.take() {
                        item.image_file = Some(normalize_image_file(&f));
                    }
                }
                items.push(item);
            }
        }
        self.items = items;
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string(&self.items) {
            let _ = fs::write(&self.file_path, json);
        }
    }

    /// Newest-first list for the UI.
    pub fn list(&self) -> Vec<Item> {
        self.items.clone()
    }

    /// Add a captured text entry. Returns (created, item).
    pub fn add_text(&mut self, text: &str) -> (bool, Item) {
        let hash = hash_text(text);
        if let Some(pos) = self.items.iter().position(|i| i.hash == hash) {
            // Bump to top rather than duplicate.
            let mut item = self.items.remove(pos);
            item.created_at = crate::state::now_i64();
            self.items.insert(0, item.clone());
            self.enforce_caps();
            self.save();
            return (false, item);
        }
        let item = Item {
            id: uid(),
            item_type: "text".to_string(),
            hash,
            created_at: crate::state::now_i64(),
            pinned: false,
            text: Some(text.to_string()),
            sensitive: None,
            image_file: None,
        };
        self.items.insert(0, item.clone());
        self.enforce_caps();
        self.save();
        (true, item)
    }

    /// Add a captured image entry (png bytes, already resized/encoded).
    pub fn add_image(&mut self, png: &[u8]) -> (bool, Item) {
        let hash = hash_bytes(png);
        if let Some(pos) = self.items.iter().position(|i| i.hash == hash) {
            let mut item = self.items.remove(pos);
            item.created_at = crate::state::now_i64();
            self.items.insert(0, item.clone());
            self.enforce_caps();
            self.save();
            return (false, item);
        }
        let id = uid();
        let image_file = self.write_image(png, &id);
        let item = Item {
            id,
            item_type: "image".to_string(),
            hash,
            created_at: crate::state::now_i64(),
            pinned: false,
            text: None,
            sensitive: None,
            image_file: Some(image_file),
        };
        self.items.insert(0, item.clone());
        self.enforce_caps();
        self.save();
        (true, item)
    }

    fn write_image(&self, png: &[u8], id: &str) -> String {
        let file = self.images_dir.join(format!("{}.png", id));
        let _ = fs::write(&file, png);
        file.to_string_lossy().into_owned()
    }

    pub fn set_sensitive(&mut self, id: &str, sensitive: bool) -> bool {
        match self.items.iter_mut().find(|i| i.id == id) {
            Some(item) => {
                item.sensitive = Some(sensitive);
                self.save();
                true
            }
            None => false,
        }
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> bool {
        match self.items.iter_mut().find(|i| i.id == id) {
            Some(item) => item.pinned = pinned,
            None => return false,
        }
        self.sort_items();
        self.save();
        true
    }

    pub fn remove(&mut self, id: &str) -> bool {
        match self.items.iter().position(|i| i.id == id) {
            Some(pos) => {
                let item = self.items.remove(pos);
                // Keep the image file so the delete can be undone.
                self.undo_stack.push(item);
                if self.undo_stack.len() > 10 {
                    self.undo_stack.remove(0);
                }
                self.save();
                true
            }
            None => false,
        }
    }

    /// Re-insert the most recently removed item (undo delete).
    pub fn undo(&mut self) -> Option<Item> {
        let item = self.undo_stack.pop()?;
        self.items.insert(0, item.clone());
        self.sort_items();
        self.save();
        Some(item)
    }

    /// Edit a text item's content in place.
    pub fn edit(&mut self, id: &str, text: &str) -> Option<Item> {
        let item = self.items.iter_mut().find(|i| i.id == id)?;
        if item.item_type != "text" {
            return None;
        }
        item.text = Some(text.to_string());
        item.hash = hash_text(text);
        let out = item.clone();
        self.save();
        Some(out)
    }

    /// Purge non-pinned items older than maxAgeDays (0 = never).
    pub fn purge_expired(&mut self, max_age_days: i64) -> usize {
        if max_age_days <= 0 {
            return 0;
        }
        let cutoff = crate::state::now_i64() - max_age_days * 24 * 60 * 60 * 1000;
        let before = self.items.len();
        let mut dropped_files = Vec::new();
        self.items.retain(|i| {
            let keep = i.pinned || i.created_at >= cutoff;
            if !keep && i.item_type == "image" {
                if let Some(f) = &i.image_file {
                    dropped_files.push(f.clone());
                }
            }
            keep
        });
        for f in dropped_files {
            let _ = fs::remove_file(&f);
        }
        if self.items.len() != before {
            self.save();
        }
        before - self.items.len()
    }

    /// Merge imported items (dedup by hash), newest wins.
    pub fn import_items(&mut self, arr: &serde_json::Value) -> usize {
        let Some(list) = arr.as_array() else {
            return 0;
        };
        let mut added = 0;
        for inc in list {
            let item_type = inc.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if item_type != "text" && item_type != "image" {
                continue;
            }
            let hash = if item_type == "text" {
                hash_text(inc.get("text").and_then(|v| v.as_str()).unwrap_or(""))
            } else {
                inc.get("hash").and_then(|v| v.as_str()).unwrap_or("").to_string()
            };
            if self.items.iter().any(|i| i.hash == hash) {
                continue;
            }
            let mut item = Item {
                id: uid(),
                item_type: item_type.to_string(),
                hash,
                created_at: inc
                    .get("createdAt")
                    .and_then(|v| v.as_i64())
                    .unwrap_or_else(crate::state::now_i64),
                pinned: inc.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false),
                text: None,
                sensitive: inc.get("sensitive").and_then(|v| v.as_bool()),
                image_file: None,
            };
            if item_type == "text" {
                item.text =
                    Some(inc.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string());
            } else {
                // Accept both v1 export keys (imageSrc / imageFile).
                let src = inc
                    .get("imageSrc")
                    .or_else(|| inc.get("imageFile"))
                    .and_then(|v| v.as_str());
                match src {
                    Some(s) => item.image_file = Some(normalize_image_file(s)),
                    None => continue,
                }
            }
            self.items.insert(0, item);
            added += 1;
        }
        self.sort_items();
        self.enforce_caps();
        self.save();
        added
    }

    pub fn clear(&mut self) {
        for i in &self.items {
            if i.item_type == "image" {
                if let Some(f) = &i.image_file {
                    let _ = fs::remove_file(f);
                }
            }
        }
        self.items.clear();
        self.save();
    }

    /// Pinned first (by newest), then unpinned (by newest).
    fn sort_items(&mut self) {
        self.items.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.created_at.cmp(&a.created_at))
        });
    }

    /// Keep pinned items; trim oldest unpinned beyond caps.
    fn enforce_caps(&mut self) {
        let mut dropped_files: Vec<String> = Vec::new();

        let mut unpinned: Vec<Item> =
            self.items.iter().filter(|i| !i.pinned).cloned().collect();
        let image_count = unpinned.iter().filter(|i| i.item_type == "image").count();
        if image_count > MAX_IMAGE_ITEMS {
            let mut seen = 0;
            unpinned.retain(|i| {
                if i.item_type == "image" {
                    seen += 1;
                    if seen > MAX_IMAGE_ITEMS {
                        if let Some(f) = &i.image_file {
                            dropped_files.push(f.clone());
                        }
                        return false;
                    }
                }
                true
            });
        }

        let pinned: Vec<Item> = self.items.iter().filter(|i| i.pinned).cloned().collect();
        let mut combined = pinned;
        combined.extend(unpinned);
        if combined.len() > MAX_ITEMS {
            let overflow = combined.len() - MAX_ITEMS;
            let mut removable: Vec<String> = Vec::new();
            for idx in (0..combined.len()).rev() {
                if removable.len() >= overflow {
                    break;
                }
                if !combined[idx].pinned {
                    if combined[idx].item_type == "image" {
                        if let Some(f) = &combined[idx].image_file {
                            dropped_files.push(f.clone());
                        }
                    }
                    removable.push(combined[idx].id.clone());
                }
            }
            combined.retain(|i| !removable.contains(&i.id));
        }
        self.items = combined;
        for f in dropped_files {
            let _ = fs::remove_file(&f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir()
            .join(format!("cv-store-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        let _ = fs::create_dir_all(&p);
        p
    }

    fn titem(text: &str, age_ms: i64) -> Item {
        Item {
            id: uid(),
            item_type: "text".to_string(),
            hash: hash_text(text),
            created_at: crate::state::now_i64() - age_ms,
            pinned: false,
            text: Some(text.to_string()),
            sensitive: None,
            image_file: None,
        }
    }

    #[test]
    fn add_text_dedups_and_bumps() {
        let dir = tmp("dedup");
        let mut s = Store::new(&dir);
        let (created, a) = s.add_text("hello");
        assert!(created);
        let (_, b) = s.add_text("world");
        assert_eq!(s.list().len(), 2);
        assert_eq!(s.list()[0].id, b.id);
        let (created_again, a2) = s.add_text("hello");
        assert!(!created_again);
        assert_eq!(s.list().len(), 2);
        assert_eq!(s.list()[0].id, a.id);
        assert_eq!(a2.id, a.id);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_updates_text_and_hash() {
        let dir = tmp("edit");
        let mut s = Store::new(&dir);
        s.add_text("v1");
        let id = s.list()[0].id.clone();
        let edited = s.edit(&id, "v2").unwrap();
        assert_eq!(edited.text.as_deref(), Some("v2"));
        assert_eq!(edited.hash, hash_text("v2"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_then_undo_restores() {
        let dir = tmp("undo");
        let mut s = Store::new(&dir);
        s.add_text("a");
        s.add_text("b");
        let id_a = s.list()[1].id.clone();
        assert!(s.remove(&id_a));
        assert_eq!(s.list().len(), 1);
        let undone = s.undo().unwrap();
        assert_eq!(undone.id, id_a);
        assert_eq!(s.list().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_sorts_first() {
        let dir = tmp("pin");
        let mut s = Store::new(&dir);
        s.add_text("a");
        s.add_text("b");
        let id_b = s.list()[0].id.clone();
        assert!(s.set_pinned(&id_b, true));
        assert!(s.list()[0].pinned);
        assert_eq!(s.list()[0].id, id_b);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_cap_trims_oldest_and_deletes_files() {
        let dir = tmp("imgcap");
        let mut s = Store::new(&dir);
        for i in 0..(MAX_IMAGE_ITEMS + 1) {
            s.add_image(&[i as u8; 8]);
        }
        let images: Vec<Item> = s
            .list()
            .into_iter()
            .filter(|i| i.item_type == "image")
            .collect();
        assert_eq!(images.len(), MAX_IMAGE_ITEMS);
        let file_count = fs::read_dir(dir.join("images")).unwrap().count();
        assert_eq!(file_count, MAX_IMAGE_ITEMS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn total_cap_trims_oldest_unpinned() {
        let dir = tmp("totalcap");
        let mut s = Store::new(&dir);
        for i in 0..(MAX_ITEMS + 5) {
            s.add_text(&format!("item-{}", i));
        }
        assert_eq!(s.list().len(), MAX_ITEMS);
        let newest = format!("item-{}", MAX_ITEMS + 4);
        assert_eq!(s.list()[0].text.as_deref(), Some(newest.as_str()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn purge_expired_keeps_pinned() {
        let dir = tmp("purge");
        let mut s = Store::new(&dir);
        let day = 24 * 60 * 60 * 1000;
        s.items.push(titem("old", 3 * day));
        s.items.push(titem("new", 0));
        s.items.push(titem("old-pinned", 3 * day));
        s.items[2].pinned = true;
        let removed = s.purge_expired(1);
        assert_eq!(removed, 1);
        let texts: Vec<Option<String>> = s.list().iter().map(|i| i.text.clone()).collect();
        assert!(texts.contains(&Some("new".to_string())));
        assert!(texts.contains(&Some("old-pinned".to_string())));
        assert!(!texts.contains(&Some("old".to_string())));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_dedups_and_counts() {
        let dir = tmp("import");
        let mut s = Store::new(&dir);
        s.add_text("existing");
        let arr = serde_json::json!([
            { "type": "text", "text": "existing", "createdAt": 1 },
            { "type": "text", "text": "fresh", "createdAt": 2 },
            { "type": "bogus" }
        ]);
        assert_eq!(s.import_items(&arr), 1);
        assert_eq!(s.list().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tmp("roundtrip");
        {
            let mut s = Store::new(&dir);
            s.add_text("persisted");
            let id = s.list()[0].id.clone();
            s.set_sensitive(&id, true);
        }
        let s2 = Store::new(&dir);
        assert_eq!(s2.list().len(), 1);
        assert_eq!(s2.list()[0].text.as_deref(), Some("persisted"));
        assert_eq!(s2.list()[0].sensitive, Some(true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_image_file_cases() {
        assert_eq!(
            normalize_image_file("file:///C:/Users/x/AppData/Roaming/ClipVault/images/a.png"),
            "C:/Users/x/AppData/Roaming/ClipVault/images/a.png"
        );
        assert_eq!(normalize_image_file("file:///Users/x/a.png"), "/Users/x/a.png");
        assert_eq!(normalize_image_file("file:///C:/a%20b.png"), "C:/a b.png");
        assert_eq!(normalize_image_file("C:\\Users\\x\\a.png"), "C:/Users/x/a.png");
        assert_eq!(normalize_image_file("/Users/x/a.png"), "/Users/x/a.png");
    }

    #[test]
    fn hash_and_uid_shape() {
        let h = hash_text("abc");
        assert_eq!(h.len(), 32);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(h, hash_text("abc"));
        assert_ne!(h, hash_text("abd"));
        let u = uid();
        let (_, suffix) = u.split_once('-').expect("uid has a dash");
        assert_eq!(suffix.len(), 8);
        assert!(suffix.chars().all(|c| c.is_ascii_hexdigit()));
    }
}