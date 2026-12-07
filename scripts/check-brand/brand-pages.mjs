// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// check-brand items 4 to 7: favicon set and social card, name, mark, footer and tagline (STANDARD.md 8.1, 8.3, 8.7, 8.8).
import fs from 'node:fs';
import path from 'node:path';
import { icoSizes, pngInfo, pngOpaque, visibleText } from './brand-files.mjs';

const meta = (html, prop) => html.match(new RegExp(`<meta\\s+(?:property|name)="${prop}"\\s+content="([^"]*)"`, 'i'))?.[1];

function png(file, add, what) {
  if (!fs.existsSync(file)) return add(4, `${what} is missing`) ?? null;
  const info = pngInfo(fs.readFileSync(file));
  if (!info) add(4, `${what} is not a PNG`);
  return info;
}

export function checkIcons(t, add) {
  const d = t.dir;
  for (const f of ['favicon.svg', 'favicon.ico', 'apple-touch-icon.png']) if (!fs.existsSync(path.join(d, f)) && !fs.existsSync(path.join(d, 'img', f))) add(4, `${f} is missing`);
  if (fs.existsSync(path.join(d, 'favicon.ico'))) {
    const sizes = icoSizes(fs.readFileSync(path.join(d, 'favicon.ico')));
    if (!sizes || ![16, 32].every((s) => sizes.includes(s))) add(4, `favicon.ico must hold 16 and 32 px images, found ${sizes ?? 'not an icon file'}`);
  }
  const apple = fs.existsSync(path.join(d, 'apple-touch-icon.png')) ? png(path.join(d, 'apple-touch-icon.png'), add, 'apple-touch-icon.png') : null;
  if (apple && (apple.width !== 180 || apple.height !== 180)) add(4, `apple-touch-icon.png is ${apple.width}x${apple.height}, not 180x180`);
  if (apple && pngOpaque(apple) === false) add(4, 'apple-touch-icon.png is not opaque');
  if (t.pages.some((p) => /rel="manifest"/.test(p.html))) {
    for (const f of ['icon-192.png', 'icon-512.png']) if (!fs.existsSync(path.join(d, f))) add(4, `${f} is missing (the site has a manifest)`);
    if (!fs.readdirSync(d).some((f) => /maskable/.test(f))) add(4, 'no maskable 512 icon (the site has a manifest)');
  }
  for (const p of t.pages) {
    for (const [rel, want] of [['icon', '/favicon.ico'], ['icon', '/favicon.svg'], ['apple-touch-icon', '/apple-touch-icon.png']]) {
      if (!new RegExp(`<link\\s+rel="${rel}"\\s+href="${want}"`).test(p.html)) add(4, `${p.rel}: <head> does not link ${want}`);
    }
    const og = meta(p.html, 'og:image');
    if (!og) add(4, `${p.rel}: no og:image`);
    else ogSize(t, og, add, p.rel);
  }
}

function ogSize(t, url, add, where) {
  const file = path.join(t.dir, new URL(url, 'https://x.invalid/').pathname);
  const info = fs.existsSync(file) ? pngInfo(fs.readFileSync(file)) : null;
  if (!info) add(4, `${where}: og:image ${url} is not a PNG in ${t.dir}`);
  else if (info.width !== 1200 || info.height !== 630) add(4, `${where}: og:image is ${info.width}x${info.height}, not 1200x630`);
}

export function checkName(t, brand, add) {
  const { name } = brand;
  for (const p of t.pages) {
    const title = p.html.match(/<title>([^<]*)<\/title>/)?.[1];
    if (!title || !title.includes(name)) add(5, `${p.rel}: <title> "${title ?? ''}" does not contain ${name}`);
    if (t.kind === 'site' && p.rel === 'index.html' && !(title ?? '').startsWith(`${name}: `)) add(5, `index.html: the home <title> must start with "${name}: "`);
    const site = meta(p.html, 'og:site_name');
    if (site !== name && (t.kind === 'site' || site !== undefined)) add(5, `${p.rel}: og:site_name is "${site ?? ''}", not ${name}`);
  }
  for (const f of t.texts) for (const bad of brand.notNames ?? []) if (f.text.includes(bad)) add(5, `${f.file}: contains "${bad}" (use ${name})`);
}

export function checkMark(t, brand, add) {
  const { name } = brand;
  for (const p of t.pages) {
    const header = p.html.match(/<header[\s\S]*?<\/header>/)?.[0] ?? '';
    const ok = [...header.matchAll(/<a\s[^>]*>/g)].some((m) => /href="\/"/.test(m[0]) && m[0].includes(`aria-label="${name} home"`));
    if (!ok) add(6, `${p.rel}: no header link to / with aria-label="${name} home"`);
  }
  for (const s of t.svgs) {
    if (/<text[\s>]/.test(s.text)) add(6, `${s.file}: contains <text>; use outlines`);
    const title = s.text.match(/<title[^>]*>([^<]*)<\/title>/)?.[1];
    if (title === undefined) add(6, `${s.file}: no <title>`);
    else if (title.trim() !== name) add(6, `${s.file}: <title> is "${title.trim()}", not ${name}`);
    if (/<(linear|radial)Gradient/i.test(s.text)) add(6, `${s.file}: uses a gradient`);
    const vb = s.text.match(/viewBox="\s*[\d.-]+\s+[\d.-]+\s+([\d.]+)\s+([\d.]+)\s*"/);
    const attr = (tag, a) => tag.match(new RegExp(`\\b${a}="([\\d.]+)"`))?.[1];
    const box = vb && [...s.text.matchAll(/<rect\b[^>]*>/g)].some((m) => attr(m[0], 'width') === vb[1] && attr(m[0], 'height') === vb[2]);
    if (box && !/favicon|tile/.test(path.basename(s.file))) add(6, `${s.file}: has a background box; tile versions are separate files`);
  }
}

export function checkFooter(t, brand, add) {
  const year = new Date().getFullYear();
  for (const f of t.footers) {
    const where = f.file;
    const text = visibleText(f.html);
    if (!text) continue;
    const need = [`${brand.name} is a project of The Doodle Project.`, `© ${year} The Doodle Project, LLC. All rights reserved.`];
    const line = brand.tagline?.text && brand.tagline?.card ? brand.tagline.text : brand.description;
    if (line) need.push(line);
    if (!text.includes(brand.name)) need.push(brand.name);
    for (const n of need) if (!text.includes(n)) add(7, `${where}: footer lacks "${n}"`);
    for (const label of ['Privacy', 'Changelog', 'Contact']) if (!f.links.has(label)) add(7, `${where}: footer has no ${label} link`);
    const contact = (f.links.get('Contact') ?? '').replace(/&#64;|%40/gi, '@');
    if (f.links.has('Contact') && !/^mailto:(support@thedoodleproject\.com|support@foliolum\.app)$/i.test(contact)) add(7, `${where}: the Contact link is "${contact}", not a mailto: to support@thedoodleproject.com or support@foliolum.app`);
    if (/@/.test(text) && !/support@(thedoodleproject\.com|foliolum\.app)/.test(text)) add(7, `${where}: the footer address is not support@thedoodleproject.com or support@foliolum.app`);
    const based = text.match(/Based on [^.]*\./g) ?? [];
    if (based.length > 1) add(7, `${where}: footer has ${based.length} "Based on" lines; it takes one`);
    if (brand.basedOn && based[0] !== `Based on ${brand.basedOn}.`) add(7, `${where}: footer must say "Based on ${brand.basedOn}." (found "${based[0] ?? 'nothing'}")`);
    if (based.some((b) => b.includes('©'))) add(7, `${where}: the "Based on" line carries a ©`);
    for (const m of text.matchAll(/©[^.]*/g)) if (!/^© \d{4} The Doodle Project, LLC$/.test(m[0].trim())) add(7, `${where}: a © names a holder other than The Doodle Project, LLC ("${m[0].trim().slice(0, 40)}")`);
  }
  const tag = brand.tagline ?? {};
  const words = (tag.text ?? '').trim().split(/\s+/).filter(Boolean).length;
  if (words > 12) add(7, `the tagline has ${words} words; the limit is 12`);
  if (tag.text && !tag.card) add(7, 'brand.json has a tagline but no tagline.card (Derek must approve it on a card)');
  if (!tag.card) for (const p of t.pages) if (/class="[^"]*\btagline\b/.test(p.html)) add(7, `${p.rel}: shows a tagline element while tagline.card is empty`);
  if (tag.card && tag.text) {
    const home = t.pages.find((p) => p.rel === 'index.html');
    if (home && !visibleText(home.html).includes(tag.text)) add(7, 'index.html does not show the approved tagline');
  }
}

export function checkApp(t, brand, add) {
  const { name } = brand;
  for (const m of t.manifests) {
    let j = {};
    try { j = JSON.parse(m.text); } catch { add(5, `${m.file}: not valid JSON`); }
    for (const k of ['name', 'short_name']) if (j[k] !== name) add(5, `${m.file}: ${k} is "${j[k] ?? ''}", not ${name}`);
  }
  for (const f of t.texts) {
    if (/(^|\/)(about|licen[cs]es?)(\/|\.|$)/i.test(f.file)) continue;
    // foliolum: the one plain "Based on <Upstream>." line the standard allows (8.8, 8.9) is not a finding.
    const text = brand.basedOn ? f.text.replace(`Based on ${brand.basedOn}.`, '') : f.text;
    for (const n of brand.deny?.names ?? []) if (new RegExp(`\\b${n}\\b`, 'i').test(text)) add(5, `${f.file}: shows the upstream name ${n} outside the About or Licences page`);
    for (const c of brand.deny?.colours ?? []) if (text.toLowerCase().includes(c.toLowerCase())) add(2, `${f.file}: uses the upstream colour ${c}`);
  }
}
