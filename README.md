# ClipVault

A cross-platform **clipboard history manager with instant search** for macOS and Windows, built with Tauri 2 (Rust). One codebase, native binaries in single-digit megabytes.

![icon](assets/icon.png)

## What it does

- **Captures everything you copy** — text and images — in the background.
- **Instant search** across your history as you type.
- **Click the card to paste**: click anywhere on an item (or press `Enter`) and it copies the value, hides the palette, returns focus to the window you were working in, and pastes it into your field automatically. The value also stays on the clipboard for a manual `Ctrl+V`.
- **Global shortcut** `Ctrl+Shift+V` (Windows) / `Cmd+Shift+V` (macOS) opens the palette near your cursor.
- **Tray / menu-bar icon** to open, capture, clear, or quit.
- **Runs at startup** — launches when you sign in; toggle it in Settings anytime.
- **Settings panel** — the toolbar `Settings` button: shortcut, run-at-startup, always-on-top, blur, pause, retention and exclusion rules. Changes apply immediately.
- **Pin** frequently-used snippets so they stay on top and are never auto-evicted.
- **Delete** individual items or **clear all** (with a confirm step).
- **Keyboard navigation**: `↑` / `↓` to move, `Enter` to copy, `Esc` to clear the search.
- **Dark & light** themes follow your system.
- History is **stored locally** on your machine (never uploaded).

## Added after a market review (Ditto / CopyQ / Paste / ClipboardFusion / Maccy)

These close the gaps competitors leave open:

- **Pause / resume capture** — stop recording during sensitive work (tray + toolbar toggle).
- **Exclusion rules** — regex patterns that prevent matching clipboard text from ever being stored.
- **Sensitive items** — mark an entry to blur its preview until you reveal it.
- **Retention (TTL)** — auto-purge non-pinned items older than N days.
- **Inline editing** — edit an item's text before pasting.
- **Undo delete** — a toast lets you restore the last removed item.
- **Number quick-paste** — press `1`–`9` to paste the 1st–9th visible item.
- **Filter & sort** — by type (all/text/images) and order (newest/oldest).
- **Regex search** — optional regex mode in the search box.
- **Import / export** — back up or merge history as JSON.
- **Tray quick-paste** — a "Recent" submenu pastes the top items without opening the palette.
- **Customizable hotkey, always-on-top & run-at-startup** — stored in settings.

## Install

Download the latest build from [GitHub Releases](https://github.com/gsrajeni/clipvault/releases):

- **Windows** — `ClipVault_<ver>_x64-setup.exe`: NSIS installer, installs for your user (no admin rights needed).
- **macOS** — `ClipVault_<ver>_<arch>.dmg`: drag to Applications. Builds are unsigned, so on first launch right-click → Open.

On first launch ClipVault migrates history from an older ClipVault install automatically and registers itself to run at login — turn that off anytime in Settings → *Run ClipVault at startup*.

## Run it in development

Requires Node.js 18+ and the Rust stable toolchain (MSVC Build Tools on Windows, Xcode command-line tools on macOS).

```bash
npm install
npm run dev
```

Then copy something and press `Ctrl+Shift+V` / `Cmd+Shift+V`, or click the tray icon.

> Icons are already generated in `assets/` and `src-tauri/icons/`. To regenerate the platform icon set from `assets/icon.png`: `npm run icons`.

## Package installers

```bash
npm run build   # tauri build
```

- **Windows** → `src-tauri/target/release/bundle/nsis/ClipVault_<ver>_x64-setup.exe` (NSIS installer)
- **macOS** → `src-tauri/target/release/bundle/dmg/ClipVault_<ver>_<arch>.dmg`

Build on the OS you're targeting (macOS apps must be built on macOS). Unsigned macOS builds show a Gatekeeper warning on first launch — right-click → Open to bypass.

## How it works

- `src-tauri/src/lib.rs` — app wiring: window, tray, global shortcut, auto-hide, auto-paste flow.
- `src-tauri/src/clipboard.rs` — background clipboard polling (text + images) with self-write guard.
- `src-tauri/src/store.rs` — persistent, de-duplicated history store (text + images on disk).
- `src-tauri/src/paste.rs` — paste-keystroke injection (Win32 `SendInput` / macOS `CGEvent`).
- `src-tauri/src/commands.rs` — the IPC surface the UI calls.
- `src-tauri/src/settings.rs` — persisted settings (`settings.json`) plus shortcut normalization.
- `src-tauri/src/autostart.rs` — run-at-login registration (Windows Run key, macOS LaunchAgent).
- `src-tauri/src/migrate.rs` — one-time import of history from older ClipVault installs.
- `src/renderer/` — the search UI (HTML/CSS/JS, no framework) plus `bridge-src.js`, a thin shim that exposes the same API the UI expects.

Clipboard changes are detected by lightweight polling (neither platform exposes a reliable clipboard-change event). Captured items are de-duplicated by content hash; images are downscaled and saved under your app data folder. History from an older ClipVault install is migrated automatically on first launch.

## Privacy

Everything stays on your computer. There is no network access, no telemetry, and no account.