/* Tauri bridge shim: exposes the same window.clipvault API as the Electron
 * preload script (src/preload.js), on top of Tauri invoke + events.
 * Bundled by esbuild (npm run build:bridge) into bridge.js.
 *
 * Image items are stored by the backend as plain filesystem paths; the
 * renderer needs loadable asset URLs, so every imageFile is passed through
 * convertFileSrc on the way in and out. */
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

function mapItem(item) {
  if (item && item.type === 'image' && item.imageFile) {
    return Object.assign({}, item, { imageFile: convertFileSrc(item.imageFile) });
  }
  return item;
}

function mapItems(items) {
  return (items || []).map(mapItem);
}

const initialPlatform =
  typeof navigator !== 'undefined' && /Mac|Darwin/i.test(navigator.platform || navigator.userAgent || '')
    ? 'darwin'
    : 'win32';

const bridge = {
  list: () => invoke('history_list').then(mapItems),
  copy: (id) => invoke('history_copy', { id }),
  paste: (id) => invoke('history_paste', { id }),
  remove: (id) => invoke('history_remove', { id }),
  pin: (id, pinned) => invoke('history_pin', { id, pinned }),
  sensitive: (id, s) => invoke('history_sensitive', { id, sensitive: s }),
  clear: () => invoke('history_clear'),
  captureNow: () => invoke('history_capture_now').then(mapItems),
  edit: (id, text) => invoke('history_edit', { id, text }).then((it) => (it ? mapItem(it) : it)),
  undo: () => invoke('history_undo').then((it) => (it ? mapItem(it) : it)),
  exportHistory: () => invoke('history_export'),
  importHistory: () => invoke('history_import'),
  getSettings: () => invoke('settings_get'),
  setSettings: (patch) => invoke('settings_set', { patch }),
  hide: () => invoke('window_hide'),
  accessibilityStatus: () => invoke('accessibility_status'),
  accessibilityRequest: () => invoke('accessibility_request'),
  platform: initialPlatform,
  onChanged: (cb) => listen('history:update', (e) => cb(mapItems(e.payload))),
  onSettingsChanged: (cb) => listen('settings:update', (e) => cb(e.payload)),
};

window.clipvault = bridge;

invoke('app_platform')
  .then((p) => {
    bridge.platform = p;
  })
  .catch(() => {});
