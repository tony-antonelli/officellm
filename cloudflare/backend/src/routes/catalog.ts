import { Hono, type Context } from 'hono';
import { sha256HexBytes } from '../crypto';
import type { AppEnv } from '../env';
import { docTypeList, ID, MAX_ARCHIVE, requireAdmin, text, VERSION, ZIP_MAGIC } from './market';

const KINDS = new Set(['docs', 'slides', 'reels']);

type DocTypeRow = { id: string; kind: string; label_vi: string; label_en: string; hint_vi: string; hint_en: string; position: number };

type TemplateRow = {
  id: string;
  title: string;
  summary: string;
  kind: string;
  doc_types: string;
  main: string;
  version: string;
  author: string;
  size: number;
  files: number;
  sha256: string;
  object_key: string;
  position: number;
  languages?: string;
  skills?: string;
  created_at: number;
  updated_at: number;
};

type LocaleRow = {
  template_id: string;
  lang: string;
  title: string;
  summary: string;
  version: string;
  size: number;
  files: number;
  sha256: string;
  object_key: string;
  updated_at: number;
};

type TemplateMeta = {
  title: string;
  summary: string;
  kind: string;
  docTypes: string[];
  main: string;
  version: string;
  author: string;
  files: number;
  position: number;
  languages: string[];
  skills: string[] | null;
};

const LANG = /^[a-z]{2}$/;
const BASE_LANG = 'vi';

const langOf = (c: Context<AppEnv>) => {
  const v = (c.req.header('x-officellm-lang') ?? '').trim().toLowerCase().slice(0, 2);
  return LANG.test(v) ? v : BASE_LANG;
};

const languagesOf = (r: TemplateRow): string[] => {
  try {
    const v = JSON.parse(r.languages ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
};

const offered = (r: TemplateRow, lang: string) => {
  const list = languagesOf(r);
  return list.length === 0 || list.includes(lang);
};

const localized = (r: TemplateRow, l: LocaleRow | null | undefined): TemplateRow => (l
  ? { ...r, title: l.title, summary: l.summary, version: l.version, size: l.size, files: l.files, sha256: l.sha256, object_key: l.object_key, updated_at: l.updated_at }
  : r);

async function localeOf(c: Context<AppEnv>, id: string, lang: string) {
  if (lang === BASE_LANG) return null;
  return c.env.DB.prepare('SELECT * FROM market_template_locales WHERE template_id = ?1 AND lang = ?2').bind(id, lang).first<LocaleRow>();
}

const toDocType = (r: DocTypeRow) => ({
  id: r.id,
  kind: r.kind,
  label: { vi: r.label_vi, en: r.label_en },
  hint: { vi: r.hint_vi, en: r.hint_en },
});

export const skillList = (v: unknown) =>
  Array.isArray(v) ? [...new Set(v.filter((x): x is string => typeof x === 'string' && ID.test(x)))].slice(0, 20) : [];

const skillsOf = (r: TemplateRow): string[] => {
  try {
    return skillList(JSON.parse(r.skills ?? '[]'));
  } catch {
    return [];
  }
};

const toTemplate = (r: TemplateRow) => ({
  id: r.id,
  title: r.title,
  summary: r.summary,
  kind: r.kind,
  docTypes: JSON.parse(r.doc_types) as string[],
  main: r.main,
  version: r.version,
  author: r.author,
  size: r.size,
  files: r.files,
  sha256: r.sha256,
  skills: skillsOf(r),
  updatedAt: r.updated_at,
});

const MAIN = /^[A-Za-z0-9][A-Za-z0-9._/-]{0,119}$/;

export const parseTemplateMeta = (raw: string | undefined): TemplateMeta | null => {
  if (!raw) return null;
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(decodeURIComponent(raw));
  } catch {
    return null;
  }
  const meta: TemplateMeta = {
    title: text(v.title, 120),
    summary: text(v.summary, 400),
    kind: text(v.kind, 16),
    docTypes: docTypeList(v.docTypes),
    main: text(v.main, 120),
    version: text(v.version, 32),
    author: text(v.author, 120),
    files: Number.isInteger(v.files) && (v.files as number) > 0 ? (v.files as number) : 0,
    position: Number.isInteger(v.position) ? (v.position as number) : 0,
    languages: Array.isArray(v.languages) ? v.languages.filter((x): x is string => typeof x === 'string' && LANG.test(x)).slice(0, 10) : [],
    skills: Array.isArray(v.skills) ? skillList(v.skills) : null,
  };
  const ok = meta.title && meta.summary && KINDS.has(meta.kind) && MAIN.test(meta.main) && !meta.main.includes('..') && VERSION.test(meta.version);
  return ok ? meta : null;
};

const templateKey = (id: string, version: string) => `market/templates/${id}/${version}.zip`;
const localeKey = (id: string, version: string, lang: string) => `market/templates/${id}/${version}.${lang}.zip`;
const previewKey = (archiveKey: string) => archiveKey.replace(/\.zip$/, '-preview.json');
const MAX_PREVIEW = 512 * 1024;
const PREVIEW_SLIDES = 8;

export const parsePreview = (raw: unknown): { theme: string; slides: string[] } | null => {
  const v = raw as { theme?: unknown; slides?: unknown } | null;
  if (!v || typeof v !== 'object') return null;
  const theme = typeof v.theme === 'string' ? v.theme : '';
  const slides = Array.isArray(v.slides) ? v.slides : null;
  if (!slides || !slides.length || slides.length > PREVIEW_SLIDES || !slides.every((s) => typeof s === 'string' && s.length > 0)) return null;
  return { theme, slides: slides as string[] };
};

export const catalog = new Hono<AppEnv>();

catalog.get('/catalog', async (c) => {
  const lang = langOf(c);
  const [types, templates, locales] = await Promise.all([
    c.env.DB.prepare('SELECT * FROM doc_types ORDER BY position, id').all<DocTypeRow>(),
    c.env.DB.prepare('SELECT * FROM market_templates ORDER BY position, title').all<TemplateRow>(),
    lang === BASE_LANG
      ? Promise.resolve({ results: [] as LocaleRow[] })
      : c.env.DB.prepare('SELECT * FROM market_template_locales WHERE lang = ?1').bind(lang).all<LocaleRow>(),
  ]);
  const byId = new Map(locales.results.map((l) => [l.template_id, l]));
  const list = lang === BASE_LANG
    ? templates.results
    : templates.results.filter((r) => offered(r, lang)).map((r) => localized(r, byId.get(r.id)));
  c.header('cache-control', 'public, max-age=60');
  c.header('vary', 'x-officellm-lang');
  return c.json({ docTypes: types.results.map(toDocType), templates: list.map(toTemplate) });
});

catalog.get('/templates/:id/archive', async (c) => {
  const base = await c.env.DB.prepare('SELECT * FROM market_templates WHERE id = ?1').bind(c.req.param('id')).first<TemplateRow>();
  if (!base) return c.json({ error: 'not_found' }, 404);
  const row = localized(base, await localeOf(c, base.id, langOf(c)));
  const obj = await c.env.BUCKET.get(row.object_key);
  if (!obj) return c.json({ error: 'archive_missing' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/zip',
      'content-length': String(obj.size),
      'cache-control': 'public, max-age=300',
      etag: obj.httpEtag,
      'x-template-version': row.version,
      'x-template-sha256': row.sha256,
      vary: 'x-officellm-lang',
    },
  });
});

catalog.get('/templates/:id/preview', async (c) => {
  const base = await c.env.DB.prepare('SELECT * FROM market_templates WHERE id = ?1').bind(c.req.param('id')).first<TemplateRow>();
  if (!base) return c.json({ error: 'not_found' }, 404);
  const row = localized(base, await localeOf(c, base.id, langOf(c)));
  const obj = await c.env.BUCKET.get(previewKey(row.object_key));
  if (!obj) return c.json({ error: 'no_preview' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/json; charset=utf-8',
      'cache-control': 'public, max-age=300',
      etag: obj.httpEtag,
      'x-template-version': row.version,
      vary: 'x-officellm-lang',
    },
  });
});

export const catalogAdmin = new Hono<AppEnv>();

catalogAdmin.use('*', requireAdmin);

catalogAdmin.put('/doc-types', async (c) => {
  let body: unknown;
  try {
    body = await c.req.json();
  } catch {
    return c.json({ error: 'invalid_body' }, 400);
  }
  const list = Array.isArray((body as { docTypes?: unknown })?.docTypes) ? (body as { docTypes: Record<string, unknown>[] }).docTypes : null;
  if (!list || list.length > 50) return c.json({ error: 'invalid_body' }, 400);
  const rows = list.map((d, i) => {
    const label = (d.label ?? {}) as Record<string, unknown>;
    const hint = (d.hint ?? {}) as Record<string, unknown>;
    return {
      id: text(d.id, 32),
      kind: text(d.kind, 16),
      labelVi: text(label.vi, 80),
      labelEn: text(label.en, 80),
      hintVi: text(hint.vi, 200),
      hintEn: text(hint.en, 200),
      position: (i + 1) * 10,
    };
  });
  if (rows.some((r) => !docTypeList([r.id]).length || !KINDS.has(r.kind) || !r.labelVi || !r.labelEn)) return c.json({ error: 'invalid_body' }, 400);
  await c.env.DB.batch([
    c.env.DB.prepare('DELETE FROM doc_types'),
    ...rows.map((r) =>
      c.env.DB.prepare('INSERT INTO doc_types (id, kind, label_vi, label_en, hint_vi, hint_en, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)')
        .bind(r.id, r.kind, r.labelVi, r.labelEn, r.hintVi, r.hintEn, r.position)),
  ]);
  const { results } = await c.env.DB.prepare('SELECT * FROM doc_types ORDER BY position, id').all<DocTypeRow>();
  return c.json({ docTypes: results.map(toDocType) });
});

catalogAdmin.put('/templates/:id', async (c) => {
  const id = c.req.param('id');
  if (!ID.test(id)) return c.json({ error: 'invalid_id' }, 400);
  const meta = parseTemplateMeta(c.req.header('x-template-meta'));
  if (!meta) return c.json({ error: 'invalid_meta' }, 400);
  if (Number(c.req.header('content-length') ?? 0) > MAX_ARCHIVE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_ARCHIVE) return c.json({ error: 'invalid_archive' }, 400);
  const head = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
  if (!ZIP_MAGIC.every((b, i) => head[i] === b)) return c.json({ error: 'invalid_archive' }, 400);

  const sha256 = await sha256HexBytes(bytes);
  const lang = (c.req.header('x-template-lang') ?? '').trim().toLowerCase();
  if (lang && (!LANG.test(lang) || lang === BASE_LANG)) return c.json({ error: 'invalid_lang' }, 400);
  if (lang) {
    const base = await c.env.DB.prepare('SELECT * FROM market_templates WHERE id = ?1').bind(id).first<TemplateRow>();
    if (!base) return c.json({ error: 'not_found' }, 404);
    const key = localeKey(id, meta.version, lang);
    await c.env.BUCKET.put(key, bytes, { httpMetadata: { contentType: 'application/zip' }, customMetadata: { template: id, version: meta.version, sha256, lang } });
    const old = await c.env.DB.prepare('SELECT object_key FROM market_template_locales WHERE template_id = ?1 AND lang = ?2').bind(id, lang).first<{ object_key: string }>();
    await c.env.DB.prepare(
      `INSERT INTO market_template_locales (template_id, lang, title, summary, version, size, files, sha256, object_key, updated_at)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
       ON CONFLICT (template_id, lang) DO UPDATE SET title = excluded.title, summary = excluded.summary, version = excluded.version,
         size = excluded.size, files = excluded.files, sha256 = excluded.sha256, object_key = excluded.object_key, updated_at = excluded.updated_at`,
    ).bind(id, lang, meta.title, meta.summary, meta.version, bytes.byteLength, meta.files, sha256, key, Date.now()).run();
    if (old && old.object_key !== key) await c.env.BUCKET.delete([old.object_key, previewKey(old.object_key)]);
    const l = await c.env.DB.prepare('SELECT * FROM market_template_locales WHERE template_id = ?1 AND lang = ?2').bind(id, lang).first<LocaleRow>();
    return c.json({ template: toTemplate(localized(base, l)), lang });
  }
  const key = templateKey(id, meta.version);
  await c.env.BUCKET.put(key, bytes, { httpMetadata: { contentType: 'application/zip' }, customMetadata: { template: id, version: meta.version, sha256 } });
  const previous = await c.env.DB.prepare('SELECT object_key FROM market_templates WHERE id = ?1').bind(id).first<{ object_key: string }>();
  const now = Date.now();
  await c.env.DB.prepare(
    `INSERT INTO market_templates (id, title, summary, kind, doc_types, main, version, author, size, files, sha256, object_key, position, languages, skills, created_at, updated_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?15, COALESCE(?16, '[]'), ?14, ?14)
     ON CONFLICT (id) DO UPDATE SET title = excluded.title, summary = excluded.summary, kind = excluded.kind, doc_types = excluded.doc_types,
       main = excluded.main, version = excluded.version, author = excluded.author, size = excluded.size, files = excluded.files,
       sha256 = excluded.sha256, object_key = excluded.object_key, position = excluded.position, languages = excluded.languages,
       skills = COALESCE(?16, market_templates.skills), updated_at = excluded.updated_at`,
  ).bind(id, meta.title, meta.summary, meta.kind, JSON.stringify(meta.docTypes), meta.main, meta.version, meta.author,
    bytes.byteLength, meta.files, sha256, key, meta.position, now, JSON.stringify(meta.languages),
    meta.skills ? JSON.stringify(meta.skills) : null).run();
  if (previous && previous.object_key !== key) await c.env.BUCKET.delete([previous.object_key, previewKey(previous.object_key)]);
  const row = await c.env.DB.prepare('SELECT * FROM market_templates WHERE id = ?1').bind(id).first<TemplateRow>();
  return c.json({ template: toTemplate(row!) });
});

catalogAdmin.put('/templates/:id/skills', async (c) => {
  const body = await c.req.json<{ skills?: unknown }>().catch(() => null);
  if (!body || !Array.isArray(body.skills)) return c.json({ error: 'invalid_skills' }, 400);
  const skills = skillList(body.skills);
  const res = await c.env.DB.prepare('UPDATE market_templates SET skills = ?2, updated_at = ?3 WHERE id = ?1')
    .bind(c.req.param('id'), JSON.stringify(skills), Date.now()).run();
  if (!res.meta.changes) return c.json({ error: 'not_found' }, 404);
  const row = await c.env.DB.prepare('SELECT * FROM market_templates WHERE id = ?1').bind(c.req.param('id')).first<TemplateRow>();
  return c.json({ template: toTemplate(row!) });
});

catalogAdmin.put('/templates/:id/preview', async (c) => {
  const lang = (c.req.header('x-template-lang') ?? '').trim().toLowerCase();
  const row = lang && lang !== BASE_LANG
    ? await c.env.DB.prepare('SELECT object_key FROM market_template_locales WHERE template_id = ?1 AND lang = ?2').bind(c.req.param('id'), lang).first<{ object_key: string }>()
    : await c.env.DB.prepare('SELECT object_key FROM market_templates WHERE id = ?1').bind(c.req.param('id')).first<{ object_key: string }>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  if (Number(c.req.header('content-length') ?? 0) > MAX_PREVIEW) return c.json({ error: 'too_large' }, 413);
  const raw = await c.req.text();
  if (raw.length > MAX_PREVIEW) return c.json({ error: 'too_large' }, 413);
  let body: unknown;
  try {
    body = JSON.parse(raw);
  } catch {
    return c.json({ error: 'invalid_body' }, 400);
  }
  const preview = parsePreview(body);
  if (!preview) return c.json({ error: 'invalid_body' }, 400);
  await c.env.BUCKET.put(previewKey(row.object_key), JSON.stringify(preview), { httpMetadata: { contentType: 'application/json' } });
  return c.json({ ok: true, slides: preview.slides.length });
});

catalogAdmin.delete('/templates/:id', async (c) => {
  const id = c.req.param('id');
  const row = await c.env.DB.prepare('SELECT object_key FROM market_templates WHERE id = ?1').bind(id).first<{ object_key: string }>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  const locales = await c.env.DB.prepare('SELECT object_key FROM market_template_locales WHERE template_id = ?1').bind(id).all<{ object_key: string }>();
  await c.env.BUCKET.delete([row.object_key, previewKey(row.object_key), ...locales.results.flatMap((l) => [l.object_key, previewKey(l.object_key)])]);
  await c.env.DB.batch([
    c.env.DB.prepare('DELETE FROM market_template_locales WHERE template_id = ?1').bind(id),
    c.env.DB.prepare('DELETE FROM market_templates WHERE id = ?1').bind(id),
  ]);
  return c.json({ ok: true });
});
