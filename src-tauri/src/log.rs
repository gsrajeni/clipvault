/* Lightweight debug log (port of dlog in src/main.js): %TEMP%\clipvault-debug.log. */
use std::io::Write;

pub fn dlog(msg: &str) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = std::env::temp_dir().join("clipvault-debug.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", ts, msg);
    }
}
