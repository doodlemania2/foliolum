// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// Colour maths and the fleet colour table for check-brand.
//
// Ported from doodlemania2/fleet-presence, kits/brand/fleet_colours.py (STANDARD.md 8.4 and 8.5, table of
// 2026-12-07). When that table changes, copy the new rows here. Standard library only.

// name: [established, light --brand, dark --brand, light paper]
export const FLEET = {
  Antiphona: [true, '#0f766e', '#2dd4bf', '#fbfaf7'],
  BidJoy: [true, '#3a6a29', '#b5d96a', '#faf8ee'],
  Chores: [true, '#8a5300', '#ebb353', '#fbf7ec'],
  Claviger: [true, '#1b2540', '#9db6f0', '#faf7f0'],
  Foliolum: [true, '#8e241e', '#e58a82', '#fbf8f2'],
  MassCast: [true, '#2f4a8a', '#aebfe8', '#faf8ee'],
  FamilyTech: [false, '#634590', '#bea6eb', '#fbf8f2'],
  'Federated Journalists': [false, '#005779', '#78bee5', '#fbf8f2'],
  FedHome: [false, '#7d3d6f', '#dd9ccc', '#f7f5ef'],
  'Fediverse relay': [false, '#734a2e', '#c9ae9d', '#fbf8f2'],
  Nannaline: [false, '#b4492b', '#f0a37f', '#fff8ef'],
  SyncCraft: [false, '#656019', '#bcb873', '#f7f9f9'],
  TDPForm: [false, '#404b5b', '#8b9aab', '#fbf8f2'],
  TDPVault: [false, '#0f3d3e', '#6eb3b0', '#f7f3ea'],
  TeamTide: [false, '#156c7b', '#88d6e6', '#f6f9fb'],
};
// Dark-only exception (8.6): compared against every property's dark --brand. TDPdf Sign shares the palette.
export const DARK_ONLY = { TDPdf: ['#75b683', '#1a1a1a'] };
export const MIN_DE = 10;

export const rgb = (h) => {
  const x = h.replace('#', '');
  const f = x.length === 3 ? x.replace(/./g, (c) => c + c) : x;
  return [0, 2, 4].map((i) => parseInt(f.slice(i, i + 2), 16) / 255);
};
const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
export const isHex = (s) => /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(s);

export function contrast(a, b) {
  const lum = (h) => {
    const [r, g, bl] = rgb(h).map(lin);
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function lab(h) {
  const [r, g, b] = rgb(h).map(lin);
  const x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047;
  const y = 0.2126729 * r + 0.7151522 * g + 0.072175 * b;
  const z = (0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883;
  const f = (t) => (t > 216 / 24389 ? Math.cbrt(t) : ((24389 / 27) * t + 16) / 116);
  const [fx, fy, fz] = [f(x), f(y), f(z)];
  return [116 * fy - 16, 500 * (fx - fy), 200 * (fy - fz)];
}

export function oklch(h) {
  const [r, g, b] = rgb(h).map(lin);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return { L, C: Math.hypot(a, bb), H: (((Math.atan2(bb, a) * 180) / Math.PI) % 360 + 360) % 360 };
}

const rad = (d) => (d * Math.PI) / 180;
const deg = (r) => (r * 180) / Math.PI;
const mod360 = (d) => ((d % 360) + 360) % 360;

export function de2000(h1, h2) {
  const [L1, a1, b1] = lab(h1);
  const [L2, a2, b2] = lab(h2);
  const cb = (Math.hypot(a1, b1) + Math.hypot(a2, b2)) / 2;
  const g = 0.5 * (1 - Math.sqrt(cb ** 7 / (cb ** 7 + 25 ** 7)));
  const [a1p, a2p] = [(1 + g) * a1, (1 + g) * a2];
  const [c1p, c2p] = [Math.hypot(a1p, b1), Math.hypot(a2p, b2)];
  const h1p = mod360(deg(Math.atan2(b1, a1p)));
  const h2p = mod360(deg(Math.atan2(b2, a2p)));
  const dl = L2 - L1;
  const dc = c2p - c1p;
  let dh = 0;
  if (c1p * c2p) {
    dh = h2p - h1p;
    dh = dh > 180 ? dh - 360 : dh < -180 ? dh + 360 : dh;
  }
  const dH = 2 * Math.sqrt(c1p * c2p) * Math.sin(rad(dh / 2));
  const lb = (L1 + L2) / 2;
  const cbp = (c1p + c2p) / 2;
  let hb;
  if (!(c1p * c2p)) hb = h1p + h2p;
  else if (Math.abs(h1p - h2p) <= 180) hb = (h1p + h2p) / 2;
  else hb = h1p + h2p < 360 ? (h1p + h2p + 360) / 2 : (h1p + h2p - 360) / 2;
  const t = 1 - 0.17 * Math.cos(rad(hb - 30)) + 0.24 * Math.cos(rad(2 * hb)) + 0.32 * Math.cos(rad(3 * hb + 6)) - 0.2 * Math.cos(rad(4 * hb - 63));
  const dth = 30 * Math.exp(-(((hb - 275) / 25) ** 2));
  const rc = 2 * Math.sqrt(cbp ** 7 / (cbp ** 7 + 25 ** 7));
  const sl = 1 + (0.015 * (lb - 50) ** 2) / Math.sqrt(20 + (lb - 50) ** 2);
  const sc = 1 + 0.045 * cbp;
  const sh = 1 + 0.015 * cbp * t;
  const rt = -Math.sin(rad(2 * dth)) * rc;
  return Math.sqrt((dl / sl) ** 2 + (dc / sc) ** 2 + (dH / sh) ** 2 + rt * (dc / sc) * (dH / sh));
}

export const hueGap = (a, b) => {
  const d = Math.abs(a - b) % 360;
  return d > 180 ? 360 - d : d;
};
