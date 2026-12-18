import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const configPath = resolve(process.argv.find((a) => a.startsWith('--config='))?.slice(9) ?? join(here, '../../../content/cloudflare/backend/scripts/market-templates.json'));
const content = dirname(configPath);
const config = JSON.parse(readFileSync(configPath, 'utf8'));
const source = resolve(content, config.source);
const api = (process.env.MARKET_API ?? process.argv[2] ?? '').replace(/\/$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const out = process.argv.find((a) => a.startsWith('--out='))?.slice(6);
const dryRun = process.argv.includes('--dry-run') || !!out;
const only = process.argv.filter((a) => a.startsWith('--only=')).map((a) => a.slice(7));

if (!dryRun && (!api || !token)) {
  console.error('usage: MARKET_API=<url> ADMIN_TOKEN=<token> node scripts/publish-templates.mjs [--config=<file>] [--dry-run] [--only=<id>] [--out=<dir>]');
  process.exit(1);
}

const SKIP = new Set(['.DS_Store', '__pycache__', 'node_modules', '.git']);

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  if (SKIP.has(name)) return [];
  const p = join(dir, name);
  return statSync(p).isDirectory() ? walk(p) : [p];
});

const buildKit = (kit, root) => {
  const src = resolve(content, kit.source);
  const base = readFileSync(join(src, 'base.css'), 'utf8').trimEnd();
  const layouts = readdirSync(join(src, 'layouts')).filter((f) => f.endsWith('.html')).sort();
  const missing = kit.deck.filter((n) => !layouts.includes(`${n}.html`));
  if (missing.length) throw new Error(`slide kit: unknown layouts ${missing.join(', ')}`);
  return kit.themes.map((theme, i) => {
    const themeDir = join(src, 'themes', theme);
    const spec = JSON.parse(readFileSync(join(themeDir, 'theme.json'), 'utf8'));
    const dir = join(root, spec.template);
    const files = join(dir, 'files');
    mkdirSync(join(files, 'slides'), { recursive: true });
    mkdirSync(join(files, 'layouts'), { recursive: true });
    const template = { name: spec.name, description: spec.description, kind: 'slides', main: 'deck.json', docTypes: kit.docTypes, ...(spec.i18n ? { i18n: spec.i18n } : {}) };
    writeFileSync(join(dir, 'template.json'), `${JSON.stringify(template)}\n`);
    writeFileSync(join(files, 'theme.css'), `${base}\n\n${readFileSync(join(themeDir, 'theme.css'), 'utf8').trimEnd()}\n`);
    if (existsSync(join(themeDir, 'LICENSE'))) copyFileSync(join(themeDir, 'LICENSE'), join(files, 'THEME-LICENSE.txt'));
    for (const f of layouts) copyFileSync(join(src, 'layouts', f), join(files, 'layouts', f));
    for (const n of kit.deck) copyFileSync(join(src, 'layouts', `${n}.html`), join(files, 'slides', `${n}.html`));
    const localeRoot = join(src, 'locales');
    for (const lang of existsSync(localeRoot) ? readdirSync(localeRoot).filter((l) => /^[a-z]{2}$/.test(l)) : []) {
      const from = join(localeRoot, lang, 'layouts');
      if (!existsSync(from)) continue;
      const to = join(dir, 'locales', lang);
      mkdirSync(join(to, 'slides'), { recursive: true });
      mkdirSync(join(to, 'layouts'), { recursive: true });
      for (const f of readdirSync(from).filter((x) => x.endsWith('.html'))) copyFileSync(join(from, f), join(to, 'layouts', f));
      for (const n of kit.deck) if (existsSync(join(from, `${n}.html`))) copyFileSync(join(from, `${n}.html`), join(to, 'slides', `${n}.html`));
    }
    const deck = { title: '{{TEN_DU_AN}}', theme: 'theme.css', slides: kit.deck.map((n) => `slides/${n}.html`) };
    writeFileSync(join(files, 'deck.json'), `${JSON.stringify(deck, null, 2)}\n`);
    return [spec.template, { dir, info: { position: kit.position + i, author: spec.author ?? kit.author } }];
  });
};

const PREVIEW_SLIDES = 6;

const previewOf = (dir, spec) => {
  if (spec.kind !== 'slides' && spec.kind !== 'reels') return null;
  const files = join(dir, 'files');
  const deck = JSON.parse(readFileSync(join(files, spec.main), 'utf8'));
  const theme = deck.theme ? readFileSync(join(files, deck.theme), 'utf8') : '';
  const list = (spec.kind === 'reels' ? deck.scenes : deck.slides) ?? [];
  const slides = list
    .map((v) => (typeof v === 'string' ? v : v?.file))
    .filter((f) => typeof f === 'string')
    .slice(0, PREVIEW_SLIDES)
    .map((f) => readFileSync(join(files, f), 'utf8'));
  return slides.length ? { theme, slides } : null;
};

const kitRoot = config.slideKit ? (out ? resolve(out) : mkdtempSync(join(tmpdir(), 'officellm-slide-kit-'))) : '';
const entries = [
  ...Object.entries(config.templates).map(([id, info]) => [id, { dir: join(source, id), info }]),
  ...(config.slideKit ? buildKit(config.slideKit, kitRoot) : []),
];

const LOCALES = 'locales';

const localeVariant = (dir, spec, lang) => {
  const overlay = join(dir, LOCALES, lang);
  if (!existsSync(overlay) && !spec.i18n?.[lang]) return null;
  const work = mkdtempSync(join(tmpdir(), `officellm-template-${lang}-`));
  const files = join(work, 'files');
  mkdirSync(files, { recursive: true });
  const copyTree = (from) => {
    if (!existsSync(from)) return;
    for (const f of walk(from)) {
      const to = join(files, relative(from, f));
      mkdirSync(dirname(to), { recursive: true });
      copyFileSync(f, to);
    }
  };
  copyTree(join(dir, 'files'));
  copyTree(overlay);
  const t = spec.i18n?.[lang] ?? {};
  const { i18n, ...rest } = spec;
  writeFileSync(join(work, 'template.json'), `${JSON.stringify({ ...rest, name: t.name ?? spec.name, description: t.description ?? spec.description })}\n`);
  return work;
};

const publish = async (id, dir, info, spec, lang) => {
  const files = walk(dir).map((f) => relative(dir, f)).filter((f) => !f.startsWith(`${LOCALES}/`)).sort();
  const hash = createHash('sha256');
  for (const f of files) hash.update(f).update('\0').update(readFileSync(join(dir, f)));
  const version = `${info.version ?? '1.0.0'}-${hash.digest('hex').slice(0, 8)}`;

  const work = mkdtempSync(join(tmpdir(), 'officellm-template-'));
  const archive = join(work, `${id}.zip`);
  execFileSync('zip', ['-q', '-X', archive, ...files], { cwd: dir });
  const bytes = readFileSync(archive);
  rmSync(work, { recursive: true, force: true });

  const local = lang ? spec.i18n?.[lang] ?? {} : {};
  const meta = {
    title: lang ? local.name ?? spec.name : info.title ?? spec.name,
    summary: lang ? local.description ?? spec.description : info.summary ?? spec.description,
    kind: spec.kind,
    docTypes: info.docTypes ?? spec.docTypes ?? [],
    main: spec.main,
    version,
    author: info.author ?? config.author ?? '',
    files: files.length,
    position: info.position ?? 0,
    languages: spec.languages ?? [],
    ...(lang ? {} : Array.isArray(info.skills ?? spec.skills) ? { skills: info.skills ?? spec.skills } : {}),
  };
  const tag = lang ? `${id} [${lang}]` : id;
  console.log(`${tag} ${version} ${meta.kind} [${meta.docTypes.join(', ')}] ${files.length} files ${(bytes.length / 1024).toFixed(0)} KiB`);
  const preview = previewOf(dir, spec);
  if (preview) console.log(`  preview: ${preview.slides.length} slides`);
  if (out && preview) writeFileSync(join(resolve(out), `${id}${lang ? `.${lang}` : ''}.preview.json`), JSON.stringify(preview));
  if (dryRun) return;

  const langHeader = lang ? { 'x-template-lang': lang } : {};
  const res = await fetch(`${api}/admin/market/templates/${id}`, {
    method: 'PUT',
    headers: {
      authorization: `Bearer ${token}`,
      'content-type': 'application/zip',
      'x-template-meta': encodeURIComponent(JSON.stringify(meta)),
      ...langHeader,
    },
    body: bytes,
  });
  if (!res.ok) throw new Error(`${tag}: ${res.status} ${await res.text()}`);
  if (preview) {
    const shown = await fetch(`${api}/admin/market/templates/${id}/preview`, {
      method: 'PUT',
      headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', ...langHeader },
      body: JSON.stringify(preview),
    });
    if (!shown.ok) throw new Error(`${tag} preview: ${shown.status} ${await shown.text()}`);
  }
};

for (const [id, { dir, info }] of entries) {
  if (only.length && !only.includes(id)) continue;
  const spec = JSON.parse(readFileSync(join(dir, 'template.json'), 'utf8'));
  await publish(id, dir, info, spec, null);
  const overlays = existsSync(join(dir, LOCALES)) ? readdirSync(join(dir, LOCALES)) : [];
  const langs = [...new Set([...overlays, ...Object.keys(spec.i18n ?? {})])].filter((l) => /^[a-z]{2}$/.test(l) && l !== 'vi');
  for (const lang of langs) {
    if (spec.languages?.length && !spec.languages.includes(lang)) continue;
    const variant = localeVariant(dir, spec, lang);
    if (!variant) continue;
    try {
      await publish(id, variant, info, { ...spec, ...JSON.parse(readFileSync(join(variant, 'template.json'), 'utf8')), i18n: spec.i18n }, lang);
    } finally {
      rmSync(variant, { recursive: true, force: true });
    }
  }
}

if (kitRoot && !out) rmSync(kitRoot, { recursive: true, force: true });
