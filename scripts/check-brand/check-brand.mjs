#!/usr/bin/env node
// Vendored from doodlemania2/foliolum-site (private), scripts/ at c572128 (TDP-888), which in turn follows
// fleet-presence STANDARD.md requirement 8 and kits/brand/fleet_colours.py. Only `--app <dir>` is used
// here: CI runs it on the built web output (dist/web). Our changes to the copy are marked "foliolum:".
// Re-copy from the site when the standard or the colour table changes; do not edit the colour table here.
// check-brand: the fleet brand rules (fleet-presence STANDARD.md requirement 8, items 8.1 to 8.8) for a static
// site and its docs site, read against presence/brand.json. One line per finding, exit 1 on any.
//
//   node scripts/check-brand/check-brand.mjs                       the marketing site (public/) and the docs source (docs-site/)
//   node scripts/check-brand/check-brand.mjs --site public --docs docs-site --brand presence/brand.json
//   node scripts/check-brand/check-brand.mjs --app <dir>           a built app: fonts, tokens, colour, name, manifest, upstream deny list
//   node scripts/check-brand/check-brand.mjs --self-test           proves each check fails on a seeded bad copy
//
// The colour table and maths are in brand-colour.mjs (from fleet_colours.py). The docs site is checked from its
// source (custom.css, static/, docusaurus.config.mjs), because Docusaurus writes its pages at build time.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { walk, read } from './brand-files.mjs';
import { checkFonts } from './brand-fonts.mjs';
import { checkTokens } from './brand-tokens.mjs';
import { checkApp, checkFooter, checkIcons, checkMark, checkName } from './brand-pages.mjs';

const TEXT = /\.(html|css|svg|json|webmanifest|m?js|txt)$/;
const rel = (dir, f) => path.relative(dir, f).split(path.sep).join('/');

function base(kind, label, dir) {
  const files = walk(dir);
  const pick = (re) => files.filter((f) => re.test(f)).map((f) => ({ file: rel(dir, f), text: read(f) }));
  const t = { kind, label, dir, fontRoot: dir, css: [], svgs: pick(/\.svg$/), pages: [], footers: [], texts: [], manifests: pick(/(manifest\.json|\.webmanifest)$/) };
  t.texts = files.filter((f) => TEXT.test(f)).map((f) => ({ file: rel(dir, f), text: read(f) }));
  return { t, files, pick };
}

export function loadSite(dir) {
  const { t, files } = base('site', 'site', dir);
  t.css = files.filter((f) => f.endsWith('.css')).map((f) => ({ file: path.join(dir, rel(dir, f)), text: read(f) }));
  t.pages = files.filter((f) => f.endsWith('.html')).map((f) => ({ rel: rel(dir, f), html: read(f) }));
  t.footers = t.pages.map((p) => footerOf(p.rel, p.html));
  return t;
}

function footerOf(file, html) {
  const block = html.match(/<footer[\s\S]*?<\/footer>/)?.[0];
  if (!block) return { file, html: '', links: new Map(), missing: true };
  const links = new Map([...block.matchAll(/<a\s[^>]*href="([^"]+)"[^>]*>\s*([^<]*?)\s*<\/a>/g)].map((m) => [m[2], m[1]]));
  return { file, html: block, links };
}

export function loadDocs(docsDir) {
  const staticDir = path.join(docsDir, 'static');
  const { t } = base('docs', 'docs', staticDir);
  const cssDir = path.join(docsDir, 'src', 'css');
  t.css = walk(cssDir).filter((f) => f.endsWith('.css')).map((f) => ({ file: f, text: read(f) }));
  t.fontRoot = staticDir;
  const cfgFile = path.join(docsDir, 'docusaurus.config.mjs');
  t.config = fs.existsSync(cfgFile) ? read(cfgFile) : '';
  t.texts.push({ file: 'docusaurus.config.mjs', text: t.config });
  const logo = path.join(docsDir, 'src', 'theme', 'Logo', 'index.js');
  t.logoWrapper = fs.existsSync(logo) ? read(logo) : '';
  return t;
}

// Docusaurus pages do not exist until the build, so the docs checks read the config the build reads.
function checkDocsConfig(t, brand, add) {
  const { name } = brand;
  const year = new Date().getFullYear();
  const cfg = t.config.replace(/\$\{\s*YEAR\s*\}/g, String(year));
  const title = cfg.match(/title:\s*(?:OPERATOR\s*\?\s*'[^']*'\s*:\s*)?'([^']*)'/)?.[1];
  if (!title?.includes(name)) add(5, `docusaurus.config.mjs: title "${title ?? ''}" does not contain ${name}`);
  const site = cfg.match(/og:site_name[^}]*content:\s*'([^']*)'/)?.[1];
  if (site !== name) add(5, `docusaurus.config.mjs: og:site_name is "${site ?? ''}", not ${name}`);
  for (const want of ["'/favicon.ico'", "'/apple-touch-icon.png'", 'favicon:']) if (!cfg.includes(want)) add(4, `docusaurus.config.mjs: the head does not link ${want.replace(/'/g, '')}`);
  const image = cfg.match(/\bimage:\s*'([^']+)'/)?.[1];
  if (!image) add(4, 'docusaurus.config.mjs: no themeConfig.image (og:image)');
  else {
    const pngPath = path.join(t.dir, image);
    const buf = fs.existsSync(pngPath) ? fs.readFileSync(pngPath) : null;
    if (!buf || buf.readUInt32BE(16) !== 1200 || buf.readUInt32BE(20) !== 630) add(4, `docusaurus.config.mjs: image ${image} is not a 1200x630 PNG in static/`);
  }
  if (!/aria-label=["{`'][^>]*home/i.test(t.logoWrapper) || !t.logoWrapper.includes(`${name} home`)) add(6, `src/theme/Logo/index.js: the navbar home link needs aria-label="${name} home"`);
  const start = cfg.indexOf('footer:');
  const region = start < 0 ? '' : cfg.slice(start, cfg.indexOf('prism:', start) > 0 ? cfg.indexOf('prism:', start) : undefined);
  const links = new Map([...region.matchAll(/label:\s*'([^']+)',\s*href:\s*'([^']+)'/g)].map((m) => [m[1], m[2]]));
  t.footers = [{ file: 'docusaurus.config.mjs (footer)', html: region, links }];
  if (cfg.indexOf('footer:') < 0) add(7, 'docusaurus.config.mjs: no footer');
}

export function runChecks({ brand, site, docs, app }) {
  const out = [];
  const run = (t, extra) => {
    const add = (item, msg) => out.push(`${t.label}: [${item}] ${msg}`);
    checkFonts(t, brand, add);
    checkTokens(t, brand, add);
    extra(add);
    return t;
  };
  const counts = [];
  if (site) {
    const t = loadSite(site);
    run(t, (add) => {
      checkIcons(t, add);
      checkName(t, brand, add);
      checkMark(t, brand, add);
      for (const f of t.footers) if (f.missing) add(7, `${f.file}: no <footer>`);
      checkFooter(t, brand, add);
    });
    counts.push(`${t.pages.length} pages, ${t.svgs.length} svgs, ${t.css.length} css`);
  }
  if (docs) {
    const t = loadDocs(docs);
    run(t, (add) => {
      checkDocsConfig(t, brand, add);
      checkName({ ...t, pages: [] }, brand, add);
      checkMark({ ...t, pages: [] }, brand, add);
      checkFooter(t, brand, add);
      const fav = ['favicon.ico', 'apple-touch-icon.png'].filter((f) => !fs.existsSync(path.join(t.dir, f)));
      for (const f of fav) add(4, `static/${f} is missing`);
      if (!fs.existsSync(path.join(t.dir, 'img', 'favicon.svg'))) add(4, 'static/img/favicon.svg is missing');
    });
    counts.push(`docs: ${t.svgs.length} svgs, ${t.css.length} css`);
  }
  if (app) {
    const t = loadSite(app);
    t.label = 'app';
    t.kind = 'app';
    // foliolum: the page's own <style> blocks count as CSS (the loading screen's tokens live in index.html,
    // because the CSP allows that one inline style by hash), with root-absolute font urls read from the app dir.
    for (const p of t.pages) {
      for (const m of p.html.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/g)) t.css.push({ file: path.join(app, p.rel), text: m[1] });
    }
    run(t, (add) => {
      checkName(t, brand, add);
      checkApp(t, brand, add);
    });
    counts.push(`app: ${t.pages.length} pages, ${t.css.length} css`);
  }
  return { findings: out, counts };
}

function main(argv) {
  const arg = (k) => (argv.includes(k) ? argv[argv.indexOf(k) + 1] : null);
  if (!argv.includes('--app')) { console.error('foliolum: only --app <dir> is vendored here (the site repo runs the site and docs checks)'); return 2; }
  const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..'); // foliolum: scripts/check-brand/ is two levels down
  const brandFile = arg('--brand') ?? path.join(root, 'presence', 'brand.json');
  const brand = JSON.parse(read(brandFile));
  const app = arg('--app');
  const site = app ? null : arg('--site') ?? path.join(root, 'public');
  const docs = app ? null : arg('--docs') ?? path.join(root, 'docs-site');
  const { findings, counts } = runChecks({ brand, site, docs, app });
  for (const f of findings) console.error(f.replaceAll(`${process.cwd()}/`, ''));
  if (findings.length) {
    console.error(`check-brand: ${findings.length} finding(s)`);
    return 1;
  }
  console.log(`check-brand ok (${brand.name}; ${counts.join('; ')})`);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  Promise.resolve(main(process.argv.slice(2))).then((c) => process.exit(c));
}
