// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// File helpers for check-brand: walking a tree, tiny CSS and PNG/ICO readers. Node built-ins only.
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';

const SKIP = new Set(['node_modules', '.git', 'build', '.docusaurus']);

export const walk = (dir) => {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (SKIP.has(e.name) || e.name.startsWith('._')) return [];
    const p = path.join(dir, e.name);
    return e.isDirectory() ? walk(p) : [p];
  });
};

export const read = (p) => fs.readFileSync(p, 'utf8');

const ENTITIES = { '&copy;': '©', '&#169;': '©', '&#64;': '@', '&amp;': '&', '&nbsp;': ' ', '&rsquo;': "'", '&lsquo;': "'" };
export const visibleText = (html) =>
  html
    .replace(/<(script|style)[\s\S]*?<\/\1>/g, ' ')
    .replace(/<[^>]+>/g, ' ')
    .replace(/&[a-z#0-9]+;/gi, (m) => ENTITIES[m.toLowerCase()] ?? m)
    .replace(/\s+/g, ' ')
    .trim();

// ---- CSS: rules as { sel, media, decls }, with comments removed. One level of @media is enough here.
const splitTop = (s, sep) => {
  const out = [];
  let depth = 0;
  let cur = '';
  for (const ch of s) {
    if (ch === '(') depth++;
    if (ch === ')') depth--;
    if (ch === sep && depth === 0) {
      out.push(cur);
      cur = '';
    } else cur += ch;
  }
  out.push(cur);
  return out;
};

export const parseDecls = (body) => {
  const m = new Map();
  for (const d of splitTop(body, ';')) {
    const i = d.indexOf(':');
    if (i > 0) m.set(d.slice(0, i).trim(), d.slice(i + 1).trim());
  }
  return m;
};

export function parseRules(css, media = null, out = []) {
  const src = media === null ? css.replace(/\/\*[\s\S]*?\*\//g, '') : css;
  let i = 0;
  while (i < src.length) {
    const open = src.indexOf('{', i);
    if (open < 0) break;
    const head = src.slice(i, open).trim();
    let depth = 1;
    let j = open + 1;
    while (j < src.length && depth) {
      if (src[j] === '{') depth++;
      else if (src[j] === '}') depth--;
      j++;
    }
    const body = src.slice(open + 1, j - 1);
    if (head.startsWith('@media') || head.startsWith('@supports')) parseRules(body, head, out);
    else if (!head.startsWith('@')) out.push({ sel: head, media, decls: parseDecls(body) });
    i = j;
  }
  return out;
}

export const fontFaces = (css) =>
  [...css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/@font-face\s*\{([^}]*)\}/g)].map((m) => parseDecls(m[1]));

// ---- PNG and ICO headers
export function pngInfo(buf) {
  if (buf.length < 33 || buf.readUInt32BE(0) !== 0x89504e47) return null;
  const info = { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20), depth: buf[24], colour: buf[25], interlace: buf[28] };
  const idat = [];
  let hasTrns = false;
  for (let p = 8; p + 8 <= buf.length; ) {
    const len = buf.readUInt32BE(p);
    const type = buf.toString('latin1', p + 4, p + 8);
    if (type === 'IDAT') idat.push(buf.subarray(p + 8, p + 8 + len));
    if (type === 'tRNS') hasTrns = true;
    p += 12 + len;
  }
  return { ...info, hasTrns, idat: Buffer.concat(idat) };
}

// True when no pixel is transparent. Decodes 8-bit, non-interlaced PNGs; anything else is reported as unknown (null).
export function pngOpaque(info) {
  if (info.hasTrns) return false;
  if (info.colour !== 6 && info.colour !== 4) return true;
  if (info.depth !== 8 || info.interlace) return null;
  const bpp = info.colour === 6 ? 4 : 2;
  const stride = info.width * bpp;
  const raw = zlib.inflateSync(info.idat);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < info.height; y++) {
    const f = raw[y * (stride + 1)];
    const row = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? row[x - bpp] : 0;
      const b = prev[x];
      const c = x >= bpp ? prev[x - bpp] : 0;
      let add = 0;
      if (f === 1) add = a;
      else if (f === 2) add = b;
      else if (f === 3) add = (a + b) >> 1;
      else if (f === 4) {
        const pa = Math.abs(b - c);
        const pb = Math.abs(a - c);
        const pc = Math.abs(a + b - 2 * c);
        add = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      row[x] = (row[x] + add) & 255;
    }
    for (let x = bpp - 1; x < stride; x += bpp) if (row[x] !== 255) return false;
    prev = row;
  }
  return true;
}

export function icoSizes(buf) {
  if (buf.length < 6 || buf.readUInt16LE(0) !== 0 || buf.readUInt16LE(2) !== 1) return null;
  return Array.from({ length: buf.readUInt16LE(4) }, (_, i) => buf[6 + 16 * i] || 256);
}
