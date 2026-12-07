// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// check-brand item 1: fonts (STANDARD.md 8.2).
import fs from 'node:fs';
import path from 'node:path';
import { fontFaces } from './brand-files.mjs';

const SERIF = ['Fraunces', 'Newsreader', 'Source Serif 4', 'Literata', 'IBM Plex Serif'];
const SANS = ['Public Sans', 'Inter', 'Source Sans 3', 'IBM Plex Sans'];
const MONO = ['JetBrains Mono', 'IBM Plex Mono', 'Source Code Pro'];
// System faces that may sit in a fallback stack: the 8.2 system UI stack, Georgia and Times New Roman for serif,
// and the usual system monospace names.
const SYSTEM = ['system-ui', '-apple-system', 'Segoe UI', 'Roboto', 'Helvetica Neue', 'Arial', 'Georgia', 'Times New Roman', 'ui-monospace', 'SFMono-Regular', 'Menlo', 'Consolas', 'Liberation Mono', 'Courier New', 'Monaco'];
const GENERIC = ['serif', 'sans-serif', 'monospace', 'system-ui', 'inherit', 'initial', 'unset'];
const BANNED = ['Comic Sans', 'Comic Neue', 'Comic Relief', 'Comic Mono', 'Chalkboard', 'Chalkduster', 'Marker Felt', 'Bradley Hand', 'Segoe Print', 'Segoe Script', 'Ink Free', 'Kristen ITC', 'Jokerman', 'Papyrus', 'Gloria Hallelujah', 'Indie Flower', 'Patrick Hand', 'Permanent Marker', 'Caveat', 'Shadows Into Light', 'Architects Daughter', 'Kalam', 'Short Stack', 'Schoolbell', 'Fredoka', 'Baloo', 'Bubblegum Sans', 'Sniglet', 'Comfortaa', 'Lobster', 'Pacifico', 'Bangers', 'Luckiest Guy'];
const CDN = /fonts\.googleapis\.com|fonts\.gstatic\.com|use\.typekit\.net|fonts\.bunny\.net|cdnjs\.cloudflare\.com\/ajax\/libs\/font/i;

const lc = (s) => s.toLowerCase();
const unquote = (s) => s.trim().replace(/^['"]|['"]$/g, '').trim();
const stacksIn = (raw) => {
  const text = raw.replace(/@font-face\s*\{[^}]*\}/g, ' ');
  const out = [];
  for (const m of text.matchAll(/font-family\s*[:=]\s*("[^"]*"|'[^']*'|[^;}"]*)/g)) out.push(m[1].replace(/^["']|["']$/g, ''));
  for (const m of text.matchAll(/--[\w-]*(?:serif|sans|mono|font-family)[\w-]*\s*:\s*([^;}]*)/g)) out.push(m[1]);
  for (const m of text.matchAll(/(?:^|[;{\s])font\s*:\s*([^;}]*)/g)) {
    const fam = m[1].match(/[\d.]+(?:px|r?em|pt|%)(?:\s*\/\s*[\d.]+[a-z%]*)?\s+(.+)$/);
    if (fam) out.push(fam[1]);
  }
  return out;
};
const splitStack = (s) => s.split(',').map(unquote).filter(Boolean);

export function checkFonts(t, brand, add) {
  const exc = new Set((brand.exceptions?.fonts ?? []).map((e) => lc(e.face)));
  const approved = [...SERIF, ...SANS, ...MONO];
  const known = new Set([...approved, ...SYSTEM, ...GENERIC].map(lc));
  const sources = [...t.css, ...t.svgs, ...t.pages.map((p) => ({ file: p.rel, text: p.html }))];
  const used = new Set();
  for (const s of sources) {
    if (CDN.test(s.text)) add(1, `${s.file}: loads a font from a font CDN; self-host woff2`);
    for (const stack of stacksIn(s.text)) {
      const names = splitStack(stack);
      for (const n of names) {
        if (/^var\(/.test(n)) continue;
        if (/^(cursive|fantasy)$/i.test(n)) add(1, `${s.file}: uses the generic family ${lc(n)}, which is banned`);
        else if (BANNED.some((b) => lc(n).startsWith(lc(b)))) add(1, `${s.file}: uses the banned face ${n}`);
        else if (!known.has(lc(n)) && !exc.has(lc(n))) add(1, `${s.file}: uses ${n}, which is not on the 8.2 list`);
        else used.add(approved.find((a) => lc(a) === lc(n)) ?? null);
      }
      const last = lc(names[names.length - 1] ?? '');
      if (!names.some((n) => /^var\(/.test(n)) && !['serif', 'sans-serif', 'monospace'].includes(last)) add(1, `${s.file}: font stack "${stack.trim()}" does not end in serif, sans-serif or monospace`);
    }
  }
  used.delete(null);
  const nonMono = [...used].filter((f) => !MONO.includes(f));
  const want = new Set([brand.fonts?.display, brand.fonts?.body].filter(Boolean));
  for (const f of want) if (!approved.includes(f) && !exc.has(lc(f))) add(1, `brand.json fonts name ${f}, which is not on the 8.2 list`);
  if (nonMono.length > 2) add(1, `${nonMono.length} non-mono families are used (${nonMono.join(', ')}); the limit is two`);
  for (const f of nonMono) if (!want.has(f)) add(1, `family ${f} is used but brand.json fonts says ${[...want].join(' and ')}`);
  const css = t.css.map((c) => c.text).join('\n');
  if (used.has('Fraunces') && !/font-variation-settings\s*:\s*["']SOFT["']\s*0\s*,\s*["']WONK["']\s*0/.test(css)) add(1, 'Fraunces is used without font-variation-settings: "SOFT" 0, "WONK" 0');
  checkFontFaces(t, add);
  for (const c of t.css) {
    for (const m of c.text.matchAll(/font-size\s*:\s*([\d.]+)(rem|em|px)/g)) {
      const px = m[2] === 'px' ? +m[1] : +m[1] * 16;
      if (px < 12) add(1, `${c.file}: font-size ${m[1]}${m[2]} is under 0.75rem`);
    }
  }
}

function checkFontFaces(t, add) {
  const weights = {};
  for (const c of t.css) {
    for (const ff of fontFaces(c.text)) {
      const fam = unquote(ff.get('font-family') ?? '');
      const src = ff.get('src') ?? '';
      const urls = [...src.matchAll(/url\(\s*["']?([^"')]+)["']?\s*\)/g)].map((m) => m[1]);
      if (!urls.length) add(1, `${c.file}: @font-face ${fam} has no url() source`);
      for (const u of urls) {
        if (/^(https?:)?\/\//.test(u) || u.startsWith('data:')) add(1, `${c.file}: @font-face ${fam} source ${u.slice(0, 40)} is not a local file`);
        else if (!/\.woff2(\?.*)?$/.test(u)) add(1, `${c.file}: @font-face ${fam} source ${u} is not woff2`);
        else {
          const clean = u.split(/[?#]/)[0];
          const file = clean.startsWith('/') ? path.join(t.fontRoot, clean) : path.join(path.dirname(c.file), clean);
          if (!fs.existsSync(file)) add(1, `${c.file}: @font-face ${fam} source ${u} does not exist`);
          else if (!fs.existsSync(path.join(path.dirname(file), `OFL-${fam.replace(/ /g, '-')}.txt`))) add(1, `${path.dirname(file)}: no licence file OFL-${fam.replace(/ /g, '-')}.txt for ${fam}`);
        }
      }
      if (!/format\(\s*["']woff2["']\s*\)/.test(src)) add(1, `${c.file}: @font-face ${fam} has no format("woff2")`);
      (weights[fam] ??= new Set()).add(`${ff.get('font-weight') ?? '400'}/${ff.get('font-style') ?? 'normal'}/${urls.join()}`);
    }
  }
  for (const [fam, s] of Object.entries(weights)) if (s.size > 3) add(1, `${fam} ships ${s.size} files; the limit is three weights or one variable file`);
}

