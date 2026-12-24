/* Generates ClipVault icons with a tiny built-in PNG encoder (no deps).
 * Outputs:
 *   assets/icon.png            512x512 color  (app icon + Windows tray)
 *   assets/trayTemplate.png    64x64 monochrome (macOS tray template)
 */
const zlib = require('zlib');
const fs = require('fs');
const path = require('path');

// ---- CRC32 + PNG chunks ----------------------------------------------------
let CRC_TABLE = null;
function crc32(buf) {
  if (!CRC_TABLE) {
    CRC_TABLE = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      CRC_TABLE[n] = c >>> 0;
    }
  }
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) crc = CRC_TABLE[(crc ^ buf[i]) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const t = Buffer.from(type, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([t, data])), 0);
  return Buffer.concat([len, t, data, crc]);
}
function encodePNG(w, h, rgba) {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; ihdr[9] = 6; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  const stride = w * 4;
  const raw = Buffer.alloc(h * (1 + stride));
  for (let y = 0; y < h; y++) {
    const row = y * (1 + stride);
    raw[row] = 0;
    rgba.copy(raw, row + 1, y * stride, (y + 1) * stride);
  }
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([sig, chunk('IHDR', ihdr), chunk('IDAT', idat), chunk('IEND', Buffer.alloc(0))]);
}

// ---- Drawing primitives ----------------------------------------------------
function inRoundedRect(px, py, x, y, w, h, r) {
  if (px < x || px >= x + w || py < y || py >= y + h) return false;
  if (px >= x + r && px < x + w - r) return true;
  if (py >= y + r && py < y + h - r) return true;
  const cx = Math.max(x + r, Math.min(px, x + w - r));
  const cy = Math.max(y + r, Math.min(py, y + h - r));
  const dx = px - cx, dy = py - cy;
  return dx * dx + dy * dy <= r * r;
}
function blend(buf, W, x, y, r, g, b, a) {
  if (x < 0 || y < 0 || x >= W) return;
  const i = (y * W + x) * 4;
  const sa = a / 255, da = buf[i + 3] / 255;
  const oa = sa + da * (1 - sa);
  if (oa <= 0) { buf[i + 3] = 0; return; }
  buf[i] = Math.round((r * sa + buf[i] * da * (1 - sa)) / oa);
  buf[i + 1] = Math.round((g * sa + buf[i + 1] * da * (1 - sa)) / oa);
  buf[i + 2] = Math.round((b * sa + buf[i + 2] * da * (1 - sa)) / oa);
  buf[i + 3] = Math.round(oa * 255);
}
function fillRoundRect(buf, W, x, y, w, h, r, colorFn) {
  const x0 = Math.max(0, Math.floor(x)), y0 = Math.max(0, Math.floor(y));
  const x1 = Math.min(W, Math.ceil(x + w)), y1 = Math.min(W, Math.ceil(y + h));
  for (let py = y0; py < y1; py++) {
    for (let px = x0; px < x1; px++) {
      if (inRoundedRect(px + 0.5, py + 0.5, x, y, w, h, r)) {
        const [cr, cg, cb, ca] = colorFn(px, py);
        blend(buf, W, px, py, cr, cg, cb, ca);
      }
    }
  }
}
function punchRoundRect(buf, W, x, y, w, h, r) {
  const x0 = Math.max(0, Math.floor(x)), y0 = Math.max(0, Math.floor(y));
  const x1 = Math.min(W, Math.ceil(x + w)), y1 = Math.min(W, Math.ceil(y + h));
  for (let py = y0; py < y1; py++) {
    for (let px = x0; px < x1; px++) {
      if (inRoundedRect(px + 0.5, py + 0.5, x, y, w, h, r)) {
        const i = (py * W + px) * 4;
        buf[i] = 0; buf[i + 1] = 0; buf[i + 2] = 0; buf[i + 3] = 0;
      }
    }
  }
}

// ---- Icon geometry (fractions of canvas) -----------------------------------
function geometry(S) {
  return {
    board: { x: 0.10 * S, y: 0.12 * S, w: 0.80 * S, h: 0.78 * S, r: 0.18 * S },
    clip:  { x: 0.35 * S, y: 0.05 * S, w: 0.30 * S, h: 0.15 * S, r: 0.05 * S },
    page:  { x: 0.22 * S, y: 0.26 * S, w: 0.56 * S, h: 0.54 * S, r: 0.05 * S },
    lines: [0.10, 0.24, 0.38].map((t) => ({
      x: 0.30 * S, y: (0.26 + t) * S, w: 0.40 * S, h: 0.055 * S, r: 0.0275 * S,
    })),
  };
}
function lerp(a, b, t) { return a + (b - a) * t; }

function render(size, mono) {
  const ss = 3;                 // supersample factor for smooth edges
  const W = size * ss;
  const buf = Buffer.alloc(W * W * 4); // all zero = transparent
  const g = geometry(W);

  const boardColor = mono
    ? () => [0, 0, 0, 255]
    : (px, py) => {
        const t = Math.min(1, Math.max(0, (px + py) / (2 * W)));
        return [Math.round(lerp(99, 139, t)), Math.round(lerp(102, 92, t)), Math.round(lerp(241, 246, t)), 255];
      };
  const clipColor = mono ? () => [0, 0, 0, 255] : () => [255, 255, 255, 255];
  const pageColor = mono ? () => [0, 0, 0, 0] : () => [255, 255, 255, 255];
  const lineColor = mono ? () => [0, 0, 0, 255] : () => [165, 180, 252, 255];

  // board
  fillRoundRect(buf, W, g.board.x, g.board.y, g.board.w, g.board.h, g.board.r, boardColor);
  // clip (on top of board)
  fillRoundRect(buf, W, g.clip.x, g.clip.y, g.clip.w, g.clip.h, g.clip.r, clipColor);
  if (mono) {
    // punch the page area out so the silhouette reads as a clipboard stencil
    punchRoundRect(buf, W, g.page.x, g.page.y, g.page.w, g.page.h, g.page.r);
    // redraw text lines as solid black inside the punched page
    for (const l of g.lines) fillRoundRect(buf, W, l.x, l.y, l.w, l.h, l.r, lineColor);
  } else {
    // white page + indigo text lines
    fillRoundRect(buf, W, g.page.x, g.page.y, g.page.w, g.page.h, g.page.r, pageColor);
    for (const l of g.lines) fillRoundRect(buf, W, l.x, l.y, l.w, l.h, l.r, lineColor);
  }

  // downsample ss x ss blocks -> size
  const out = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0, gg = 0, b = 0, a = 0;
      for (let dy = 0; dy < ss; dy++) {
        for (let dx = 0; dx < ss; dx++) {
          const i = ((y * ss + dy) * W + (x * ss + dx)) * 4;
          r += buf[i]; gg += buf[i + 1]; b += buf[i + 2]; a += buf[i + 3];
        }
      }
      const n = ss * ss;
      const o = (y * size + x) * 4;
      out[o] = Math.round(r / n);
      out[o + 1] = Math.round(gg / n);
      out[o + 2] = Math.round(b / n);
      out[o + 3] = Math.round(a / n);
    }
  }
  return out;
}

const assets = path.join(__dirname, '..', 'assets');
fs.mkdirSync(assets, { recursive: true });
fs.writeFileSync(path.join(assets, 'icon.png'), encodePNG(512, 512, render(512, false)));
fs.writeFileSync(path.join(assets, 'trayTemplate.png'), encodePNG(64, 64, render(64, true)));
console.log('Icons written to', assets);
