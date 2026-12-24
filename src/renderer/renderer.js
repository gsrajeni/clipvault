/* ClipVault renderer: search, list, keyboard navigation, paste, edit, sensitive
 * blur, filters/sort, import/export, undo toast. User text via textContent only.
 */
'use strict';

const $ = (sel) => document.querySelector(sel);

const searchInput = $('#search');
const clearSearchBtn = $('#clearSearch');
const captureBtn = $('#captureBtn');
const listEl = $('#list');
const countEl = $('#count');
const clearBtn = $('#clearBtn');
const pauseBtn = $('#pauseBtn');
const filterSel = $('#filterSel');
const sortSel = $('#sortSel');
const regexChk = $('#regexChk');
const importBtn = $('#importBtn');
const exportBtn = $('#exportBtn');
const toastEl = $('#toast');
const settingsBtn = $('#settingsBtn');
const settingsModal = $('#settingsModal');
const settingsClose = $('#settingsClose');
const settingsSave = $('#settingsSave');
const setHotkey = $('#setHotkey');
const setTop = $('#setTop');
const setBlur = $('#setBlur');
const setPause = $('#setPause');
const setStartup = $('#setStartup');
const setMaxAge = $('#setMaxAge');
const setIgnore = $('#setIgnore');
const setHotkeyHint = $('#setHotkeyHint');
const axBanner = $('#axBanner');
const axGrantBtn = $('#axGrantBtn');
const setAxRow = $('#setAxRow');
const setAxBtn = $('#setAxBtn');
const setAxStatus = $('#setAxStatus');

const ICONS = {
  image: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2" ry="2"></rect><circle cx="8.5" cy="8.5" r="1.5"></circle><polyline points="21 15 16 10 5 21"></polyline></svg>',
  text: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="4" y1="7" x2="20" y2="7"></line><line x1="4" y1="12" x2="20" y2="12"></line><line x1="4" y1="17" x2="14" y2="17"></line></svg>',
  pin: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M16,12V4H17V2H7V4H8V12L6,14V16H11.2V22H12.8V16H18V14L16,12Z"/></svg>',
  trash: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"></polyline><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"></path><line x1="10" y1="11" x2="10" y2="17"></line><line x1="14" y1="11" x2="14" y2="17"></line></svg>',
  pencil: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"></path><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"></path></svg>',
  lock: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="11" rx="2"></rect><path d="M7 11V7a5 5 0 0 1 10 0v4"></path></svg>',
  eye: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8Z"></path><circle cx="12" cy="12" r="3"></circle></svg>',
  empty: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"></rect><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"></path></svg>',
};

let items = [];
let query = '';
let selectedIndex = -1;
let clearArmed = false;
let settings = null;
let editingId = null;
const revealed = new Set();
let toastTimer = null;
let settingsOpen = false;

// ---- helpers ---------------------------------------------------------------
function relTime(ts) {
  const s = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (s < 45) return 'just now';
  const m = Math.floor(s / 60);
  if (m < 60) return m + 'm ago';
  const h = Math.floor(m / 60);
  if (h < 24) return h + 'h ago';
  const d = Math.floor(h / 24);
  if (d < 7) return d + 'd ago';
  return new Date(ts).toLocaleDateString();
}

function filtered() {
  const s = settings || {};
  let view = items;
  if (s.filter === 'text') view = view.filter((i) => i.type === 'text');
  else if (s.filter === 'image') view = view.filter((i) => i.type === 'image');
  if (s.sort === 'oldest') view = [...view].reverse();
  const q = query.trim();
  if (q) {
    if (s.regexSearch) {
      let re = null;
      try { re = new RegExp(q, 'i'); } catch (_) { re = null; }
      view = view.filter((i) => i.type === 'text' && i.text && re && re.test(i.text));
    } else {
      const ql = q.toLowerCase();
      view = view.filter((i) => i.type === 'text' && i.text && i.text.toLowerCase().includes(ql));
    }
  }
  return view;
}

function svgIcon(html) {
  const span = document.createElement('span');
  span.innerHTML = html; // static, trusted markup only
  return span.firstElementChild;
}

function showToast(message, action) {
  toastEl.textContent = '';
  const label = document.createElement('span');
  label.textContent = message;
  toastEl.appendChild(label);
  if (action === true) {
    const btn = document.createElement('button');
    btn.textContent = 'Undo';
    btn.addEventListener('click', async () => {
      await window.clipvault.undo();
      hideToast();
    });
    toastEl.appendChild(btn);
  } else if (action && action.label && typeof action.onClick === 'function') {
    const btn = document.createElement('button');
    btn.textContent = action.label;
    btn.addEventListener('click', async () => {
      await action.onClick();
      hideToast();
    });
    toastEl.appendChild(btn);
  }
  toastEl.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(hideToast, 4000);
}
function hideToast() { toastEl.hidden = true; }

// ---- rendering -------------------------------------------------------------
function render() {
  const view = filtered();
  listEl.textContent = '';

  if (view.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'empty';
    empty.appendChild(svgIcon(ICONS.empty));
    const title = document.createElement('div');
    title.textContent = query ? 'No matches' : 'Clipboard is empty';
    const hint = document.createElement('div');
    hint.className = 'hint';
    if (query) hint.textContent = 'Nothing in your history matches that search.';
    else {
      hint.textContent = 'Copy something, or press ';
      const k1 = document.createElement('kbd');
      k1.textContent = window.clipvault.platform === 'darwin' ? 'Cmd' : 'Ctrl';
      const k2 = document.createElement('kbd'); k2.textContent = 'Shift+V';
      hint.append(k1, ' + ', k2, ' to open here.');
    }
    empty.append(title, hint);
    listEl.appendChild(empty);
  } else {
    if (selectedIndex >= view.length) selectedIndex = view.length - 1;
    view.forEach((item, idx) => listEl.appendChild(buildItem(item, idx === selectedIndex, idx)));
  }

  countEl.textContent = items.length + (items.length === 1 ? ' item' : ' items');
  clearSearchBtn.hidden = query.length === 0;
  syncToolbar();
}

function syncToolbar() {
  const s = settings || {};
  pauseBtn.textContent = s.capturePaused ? 'Resume' : 'Pause';
  pauseBtn.classList.toggle('active', !!s.capturePaused);
  filterSel.value = s.filter || 'all';
  sortSel.value = s.sort || 'newest';
  regexChk.checked = !!s.regexSearch;
}

function buildItem(item, selected, viewIndex) {
  const row = document.createElement('div');
  row.className = 'item' + (selected ? ' selected' : '') + (item.pinned ? ' pinned' : '');
  row.setAttribute('role', 'option');
  row.dataset.id = item.id;

  // Quick-paste number hint for the first nine visible rows.
  if (viewIndex < 9) {
    const num = document.createElement('span');
    num.className = 'numkey';
    num.textContent = String(viewIndex + 1);
    row.appendChild(num);
  }

  const body = document.createElement('div');
  body.className = 'item-body';
  body.tabIndex = 0;

  const isEditing = editingId === item.id;

  if (item.type === 'text') {
    if (isEditing) {
      const ta = document.createElement('textarea');
      ta.className = 'edit-area';
      ta.value = item.text;
      const actions = document.createElement('div');
      actions.className = 'edit-actions';
      const save = document.createElement('button');
      save.className = 'chip active';
      save.textContent = 'Save';
      save.addEventListener('click', async (e) => {
        e.stopPropagation();
        await window.clipvault.edit(item.id, ta.value);
        editingId = null;
      });
      const cancel = document.createElement('button');
      cancel.className = 'chip';
      cancel.textContent = 'Cancel';
      cancel.addEventListener('click', (e) => { e.stopPropagation(); editingId = null; render(); });
      actions.append(save, cancel);
      body.append(ta, actions);
      setTimeout(() => ta.focus(), 0);
    } else {
      const p = document.createElement('p');
      p.className = 'preview';
      p.textContent = item.text; // safe: textContent
      const sensitive = item.sensitive && settings && settings.sensitiveBlur !== false && !revealed.has(item.id);
      if (sensitive) p.classList.add('blurred');
      body.appendChild(p);
    }
  } else if (item.type === 'image' && item.imageFile) {
    const img = document.createElement('img');
    img.className = 'thumb';
    img.src = item.imageFile;
    img.alt = 'Clipboard image';
    img.loading = 'lazy';
    body.appendChild(img);
  }

  const meta = document.createElement('div');
  meta.className = 'meta';
  const badge = document.createElement('span');
  badge.className = 'badge';
  badge.appendChild(svgIcon(item.type === 'image' ? ICONS.image : ICONS.text));
  badge.appendChild(document.createTextNode(item.type));
  const time = document.createElement('span');
  time.textContent = relTime(item.createdAt);
  meta.append(badge, time);
  body.appendChild(meta);

  // Clicking the card pastes (unless editing).
  body.addEventListener('click', () => { if (!isEditing) pasteItem(item.id); });
  body.addEventListener('keydown', (e) => {
    if (isEditing) return;
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pasteItem(item.id); }
  });

  const actions = document.createElement('div');
  actions.className = 'item-actions';

  if (item.type === 'text') {
    const edit = document.createElement('button');
    edit.className = 'icon-btn';
    edit.title = 'Edit text';
    edit.appendChild(svgIcon(ICONS.pencil));
    edit.addEventListener('click', (e) => { e.stopPropagation(); editingId = item.id; render(); });
    actions.appendChild(edit);
  }

  if (item.type === 'text') {
    const lock = document.createElement('button');
    lock.className = 'icon-btn' + (item.sensitive ? ' active' : '');
    lock.title = item.sensitive ? 'Mark as not sensitive' : 'Mark as sensitive (blur)';
    lock.appendChild(svgIcon(ICONS.lock));
    lock.addEventListener('click', (e) => {
      e.stopPropagation();
      window.clipvault.sensitive(item.id, !item.sensitive);
    });
    actions.appendChild(lock);

    // Reveal toggle shown when a sensitive item is blurred.
    if (item.sensitive && settings && settings.sensitiveBlur !== false && !revealed.has(item.id)) {
      const eye = document.createElement('button');
      eye.className = 'icon-btn';
      eye.title = 'Reveal';
      eye.appendChild(svgIcon(ICONS.eye));
      eye.addEventListener('click', (e) => { e.stopPropagation(); revealed.add(item.id); render(); });
      actions.appendChild(eye);
    }
  }

  const pin = document.createElement('button');
  pin.className = 'icon-btn pin' + (item.pinned ? ' active' : '');
  pin.title = item.pinned ? 'Unpin' : 'Pin';
  pin.appendChild(svgIcon(ICONS.pin));
  pin.addEventListener('click', (e) => { e.stopPropagation(); window.clipvault.pin(item.id, !item.pinned); });

  const del = document.createElement('button');
  del.className = 'icon-btn del';
  del.title = 'Delete';
  del.appendChild(svgIcon(ICONS.trash));
  del.addEventListener('click', async (e) => {
    e.stopPropagation();
    await window.clipvault.remove(item.id);
    showToast('Item deleted', true);
  });

  actions.append(pin, del);
  row.append(body, actions);
  return row;
}

// ---- actions ---------------------------------------------------------------
async function copyItem(id) { await window.clipvault.copy(id); }
async function pasteItem(id) {
  const res = await window.clipvault.paste(id);
  if (res && res.needsAccessibility) {
    await refreshAccessibility();
    showToast('Copied! Enable Accessibility for auto-paste', {
      label: 'Enable',
      onClick: () => window.clipvault.accessibilityRequest(),
    });
  }
}

async function refreshAccessibility() {
  if (window.clipvault.platform !== 'darwin') {
    axBanner.hidden = true;
    setAxRow.hidden = true;
    return;
  }
  try {
    const trusted = await window.clipvault.accessibilityStatus();
    axBanner.hidden = !!trusted;
    setAxRow.hidden = false;
    setAxStatus.textContent = trusted
      ? 'Granted — clicking an item pastes directly into the active app.'
      : 'Not granted — if already enabled after an update, remove (−) and re-add ClipVault in Accessibility, then reopen.';
    setAxBtn.textContent = trusted ? 'Granted' : 'Grant access';
    setAxBtn.classList.toggle('active', !trusted);
  } catch (_) {}
}

async function refresh() {
  items = (await window.clipvault.list()) || [];
  render();
}

function setClearArmed(armed) {
  clearArmed = armed;
  clearBtn.textContent = armed ? 'Confirm clear?' : 'Clear all';
  clearBtn.classList.toggle('confirm', armed);
  if (armed) setTimeout(() => { if (clearArmed) setClearArmed(false); }, 2500);
}

// ---- settings modal ----------------------------------------------------------
function openSettings() {
  const s = settings || {};
  setHotkey.value = s.hotkey || '';
  if (setHotkeyHint) {
    const ex = window.clipvault.platform === 'darwin' ? 'Cmd+Shift+V' : 'Ctrl+Shift+V';
    setHotkeyHint.textContent = `Keys joined with + (for example ${ex}). Applied when you save.`;
  }
  setTop.checked = s.alwaysOnTop !== false;
  setBlur.checked = s.sensitiveBlur !== false;
  setPause.checked = !!s.capturePaused;
  setStartup.checked = s.runAtStartup !== false;
  setMaxAge.value = String(s.maxAgeDays || 0);
  setIgnore.value = (s.ignorePatterns || []).join('\n');
  settingsModal.hidden = false;
  settingsOpen = true;
  refreshAccessibility();
  setHotkey.focus();
  setHotkey.select();
}

function closeSettings() {
  settingsModal.hidden = true;
  settingsOpen = false;
  searchInput.focus();
}

async function saveSettings() {
  const hotkey = setHotkey.value.trim() || 'CommandOrControl+Shift+V';
  if (!/^[A-Za-z0-9]+(\+[A-Za-z0-9]+)*$/.test(hotkey)) {
    showToast('Invalid shortcut — use keys joined with + (e.g. Ctrl+Shift+V)');
    return;
  }
  const days = Math.max(0, parseInt(setMaxAge.value, 10) || 0);
  const patterns = setIgnore.value.split('\n').map((l) => l.trim()).filter(Boolean);
  for (const p of patterns) {
    try { new RegExp(p); } catch (_) {
      showToast('Invalid ignore pattern: ' + p);
      return;
    }
  }
  settings = await window.clipvault.setSettings({
    hotkey,
    alwaysOnTop: setTop.checked,
    sensitiveBlur: setBlur.checked,
    capturePaused: setPause.checked,
    maxAgeDays: days,
    ignorePatterns: patterns,
    runAtStartup: setStartup.checked,
  });
  closeSettings();
  render();
  showToast('Settings saved');
}

// ---- events ----------------------------------------------------------------
searchInput.addEventListener('input', () => { query = searchInput.value; selectedIndex = -1; render(); });
clearSearchBtn.addEventListener('click', () => { searchInput.value = ''; query = ''; selectedIndex = -1; render(); searchInput.focus(); });
captureBtn.addEventListener('click', async () => { await window.clipvault.captureNow(); searchInput.focus(); });

pauseBtn.addEventListener('click', async () => {
  settings = await window.clipvault.setSettings({ capturePaused: !settings.capturePaused });
  render();
});
filterSel.addEventListener('change', async () => { settings = await window.clipvault.setSettings({ filter: filterSel.value }); render(); });
sortSel.addEventListener('change', async () => { settings = await window.clipvault.setSettings({ sort: sortSel.value }); render(); });
regexChk.addEventListener('change', async () => { settings = await window.clipvault.setSettings({ regexSearch: regexChk.checked }); render(); });

importBtn.addEventListener('click', async () => { const n = await window.clipvault.importHistory(); if (n) showToast('Imported ' + n + ' items'); else render(); });
exportBtn.addEventListener('click', async () => { const p = await window.clipvault.exportHistory(); if (p) showToast('Exported to ' + p); });

settingsBtn.addEventListener('click', openSettings);
settingsClose.addEventListener('click', closeSettings);
settingsSave.addEventListener('click', saveSettings);
settingsModal.querySelector('.modal-backdrop').addEventListener('click', closeSettings);
axGrantBtn.addEventListener('click', async () => {
  await window.clipvault.accessibilityRequest();
  await refreshAccessibility();
});
setAxBtn.addEventListener('click', async () => {
  await window.clipvault.accessibilityRequest();
  await refreshAccessibility();
});

clearBtn.addEventListener('click', async () => {
  if (!clearArmed) { setClearArmed(true); return; }
  setClearArmed(false);
  await window.clipvault.clear();
});

document.addEventListener('keydown', (e) => {
  if (settingsOpen) {
    if (e.key === 'Escape') { e.preventDefault(); closeSettings(); }
    else if (e.key === 'Enter' && e.target === setHotkey) { e.preventDefault(); saveSettings(); }
    return; // modal open: keep nav / quick-paste keys away from the list
  }
  if (editingId) return; // inline edit handles its own keys
  const tag = (document.activeElement && document.activeElement.tagName) || '';
  const inField = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
  const view = filtered();

  // Number quick-paste: Cmd/Ctrl+1..9 works anywhere, bare 1..9 when not in a field.
  const quickMod = window.clipvault.platform === 'darwin' ? e.metaKey : e.ctrlKey;
  if ((!inField || (quickMod && !e.shiftKey && !e.altKey)) && e.key >= '1' && e.key <= '9') {
    const idx = Number(e.key) - 1;
    if (idx < view.length) { e.preventDefault(); pasteItem(view[idx].id); }
    return;
  }

  if (e.key === 'ArrowDown') { e.preventDefault(); selectedIndex = Math.min(view.length - 1, selectedIndex + 1); render(); scrollToSelected(); }
  else if (e.key === 'ArrowUp') { e.preventDefault(); selectedIndex = Math.max(0, selectedIndex - 1); render(); scrollToSelected(); }
  else if (e.key === 'Enter') { if (selectedIndex >= 0 && selectedIndex < view.length) { e.preventDefault(); pasteItem(view[selectedIndex].id); } }
  else if (e.key === 'Escape') {
    if (query) { searchInput.value = ''; query = ''; render(); }
    else { window.clipvault.hide(); }
  }
});

function scrollToSelected() {
  const sel = listEl.querySelector('.item.selected');
  if (sel) sel.scrollIntoView({ block: 'nearest' });
}

window.addEventListener('focus', () => {
  if (!settingsOpen) searchInput.focus();
  refreshAccessibility();
});
window.clipvault.onChanged((next) => { items = next || []; render(); });
window.clipvault.onSettingsChanged((next) => { if (next) { settings = next; render(); } });

(async () => {
  settings = await window.clipvault.getSettings();
  await refresh();
  await refreshAccessibility();
  searchInput.focus();
})();
