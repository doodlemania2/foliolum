// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// check-brand items 2 and 3: colour tokens, the muted band, contrast and distinct colour (STANDARD.md 8.4, 8.5).
import { parseRules } from './brand-files.mjs';
import { FLEET, DARK_ONLY, MIN_DE, contrast, de2000, hueGap, isHex, oklch } from './brand-colour.mjs';

export const TOKENS = ['--ink', '--muted', '--paper', '--surface', '--rule', '--ok', '--warn', '--danger', '--brand', '--on-brand', '--accent', '--focus'];
const norm = (h) => {
  const x = h.toLowerCase();
  return x.length === 4 ? `#${[1, 2, 3].map((i) => x[i] + x[i]).join('')}` : x;
};
const isDarkSel = (r) => (r.media && /prefers-color-scheme\s*:\s*dark/.test(r.media) && /^:root$|^html$/.test(r.sel)) || (!r.media && /\[data-theme=['"]?dark['"]?\]/.test(r.sel));
const isLightSel = (r) => !r.media && /^(:root|html)$/.test(r.sel);

export function tokenBlocks(css) {
  const light = new Map();
  const dark = new Map();
  for (const r of parseRules(css)) {
    if (isLightSel(r)) for (const [k, v] of r.decls) light.set(k, v);
    else if (isDarkSel(r)) for (const [k, v] of r.decls) dark.set(k, v);
  }
  return { light, dark };
}

// A token value as a hex colour, following var() one or two steps in its own block, then the light block.
function resolve(name, block, fallback, depth = 0) {
  let v = block.get(name);
  if (v === undefined) v = fallback?.get(name);
  const m = v?.match(/^var\(\s*(--[\w-]+)\s*\)$/);
  if (m && depth < 3) return resolve(m[1], block, fallback, depth + 1);
  return v;
}

export function checkTokens(t, brand, add) {
  const css = t.css.map((c) => c.text).join('\n');
  const { light, dark } = tokenBlocks(css);
  const darkOnly = !!brand.exceptions?.darkOnly;
  const modes = darkOnly ? [['dark', dark, null]] : [['light', light, null], ['dark', dark, light]];
  const val = {};
  for (const [mode, block, fb] of modes) {
    val[mode] = {};
    for (const tok of TOKENS) {
      if (!block.has(tok)) {
        add(2, `${tok} is missing from the ${mode === 'dark' ? 'dark block' : ':root'}`);
        continue;
      }
      const v = resolve(tok, block, fb);
      if (!isHex(v ?? '')) add(2, `${tok} in ${mode} is "${v}", not a hex colour`);
      else val[mode][tok] = norm(v);
    }
    checkAgainstJson(mode, val[mode], brand, add);
    checkContrastAndBand(mode, val[mode], add);
  }
  if (!darkOnly && val.light['--brand'] && val.dark['--brand']) {
    const a = oklch(val.light['--brand']);
    const b = oklch(val.dark['--brand']);
    if (hueGap(a.H, b.H) > 30) add(2, `dark --brand hue ${b.H.toFixed(0)} is not in the same family as light ${a.H.toFixed(0)}`);
  }
  checkDistinct(brand, darkOnly ? val.dark : val.light, darkOnly, add);
}

function checkAgainstJson(mode, v, brand, add) {
  const j = brand[mode];
  if (!j) return add(2, `brand.json has no "${mode}" block`);
  for (const [key, tok] of [['brand', '--brand'], ['onBrand', '--on-brand'], ['accent', '--accent'], ['paper', '--paper']]) {
    if (v[tok] && j[key] && norm(j[key]) !== v[tok]) add(2, `${tok} in ${mode} is ${v[tok]} but brand.json ${mode}.${key} is ${norm(j[key])}`);
  }
}

function checkContrastAndBand(mode, v, add) {
  const need = (a, b, min, what) => {
    if (!v[a] || !v[b]) return;
    const r = contrast(v[a], v[b]);
    if (r < min) add(2, `${mode}: ${what} is ${r.toFixed(2)}:1, under ${min}:1`);
  };
  for (const bg of ['--paper', '--surface']) {
    for (const fg of ['--brand', '--ink', '--muted', '--ok', '--warn', '--danger']) need(fg, bg, 4.5, `${fg} on ${bg}`);
    for (const fg of ['--accent', '--focus']) need(fg, bg, 3, `${fg} on ${bg}`);
  }
  need('--on-brand', '--brand', 4.5, '--on-brand on --brand');
  const band = (tok, test, what) => {
    if (!v[tok]) return;
    const o = oklch(v[tok]);
    const bad = test(o);
    if (bad) add(2, `${mode}: ${tok} ${v[tok]} (L ${o.L.toFixed(3)} C ${o.C.toFixed(3)} H ${o.H.toFixed(0)}) is outside the muted band: ${bad} (${what})`);
  };
  const chroma = (o) => (o.C > 0.15 ? `chroma over 0.15` : null);
  if (mode === 'light') {
    band('--brand', (o) => chroma(o) ?? (o.L < 0.25 || o.L > 0.6 ? 'lightness outside 0.25 to 0.60' : null), 'brand');
    band('--paper', (o) => (o.L < 0.95 ? 'lightness under 0.95' : o.C > 0.02 ? 'chroma over 0.02' : o.C >= 0.005 && (o.H < 60 || o.H > 110) ? 'hue outside 60 to 110' : null), 'paper');
  } else {
    band('--brand', (o) => chroma(o) ?? (o.L < 0.65 || o.L > 0.88 ? 'lightness outside 0.65 to 0.88' : null), 'brand');
    band('--paper', (o) => (o.L > 0.25 ? 'lightness over 0.25' : o.C > 0.035 ? 'chroma over 0.035' : null), 'paper');
  }
  band('--accent', chroma, 'accent');
  band('--focus', chroma, 'focus');
  if (v['--brand'] && v['--accent']) {
    const b = oklch(v['--brand']);
    const a = oklch(v['--accent']);
    if (b.C > 0.12 && a.C > 0.12 && hueGap(b.H, a.H) > 30) add(2, `${mode}: --brand and --accent are both saturated and ${hueGap(b.H, a.H).toFixed(0)} degrees apart (limit 30)`);
  }
}

function checkDistinct(brand, v, darkOnly, add) {
  const mine = v['--brand'];
  if (!mine) return;
  const row = FLEET[brand.name];
  if (darkOnly) {
    const own = DARK_ONLY[brand.name];
    if (!own) return add(3, `${brand.name} has no dark-only row in the 8.5 table`);
    if (norm(own[0]) !== mine) add(3, `dark --brand ${mine} differs from its 8.5 row ${own[0]}`);
    for (const [n, r] of Object.entries(FLEET)) if (de2000(mine, r[2]) < MIN_DE) add(3, `dark --brand ${mine} is ${de2000(mine, r[2]).toFixed(1)} from ${n} dark ${r[2]} (under ${MIN_DE})`);
    return;
  }
  if (!row) return add(3, `${brand.name} has no row in the 8.5 table (scripts/brand-colour.mjs, from fleet_colours.py)`);
  if (norm(row[1]) !== mine) add(3, `light --brand ${mine} differs from its 8.5 row ${row[1]}`);
  if (brand.light?.brand && norm(brand.light.brand) !== norm(row[1])) add(3, `brand.json light.brand ${brand.light.brand} differs from its 8.5 row ${row[1]}`);
  for (const [n, r] of Object.entries(FLEET)) {
    if (n === brand.name) continue;
    const d = de2000(mine, r[1]);
    if (d < MIN_DE) add(3, `light --brand ${mine} is ${d.toFixed(1)} from ${n} ${r[1]} (under ${MIN_DE})`);
  }
}
