import { Hono, type MiddlewareHandler } from 'hono';
import { safeEqual, sha256HexBytes } from '../crypto';
import type { AppEnv } from '../env';

export const ID = /^[a-z0-9][a-z0-9-]{0,63}$/;
export const VERSION = /^[0-9A-Za-z][0-9A-Za-z.+-]{0,31}$/;
export const MAX_ARCHIVE = 50 * 1024 * 1024;
const LIST_LIMIT = 200;
export const ZIP_MAGIC = [0x50, 0x4b, 0x03, 0x04];

type Row = {
  id: string;
  title: string;
  summary: string;
  description: string;
  version: string;
  tags: string;
  author: string;
  size: number;
  files: number;
  sha256: string;
  object_key: string;
  created_at: number;
  updated_at: number;
  doc_types: string;
  languages: string;
  locales?: string;
};

type Meta = {
  title: string;
  summary: string;
  description: string;
  version: string;
  tags: string[];
  author: string;
  files: number;
  docTypes: string[];
  languages: string[];
  locales: Locales;
};

export type LocaleText = { title?: string; summary?: string; description?: string };
export type Locales = Record<string, LocaleText>;

export const BASE_LANGUAGE = 'vi';

export const requestLanguage = (c: { req: { query: (k: string) => string | undefined; header: (k: string) => string | undefined } }) => {
  const v = (c.req.query('lang') || c.req.header('x-officellm-lang') || '').trim().toLowerCase().slice(0, 2);
  return /^[a-z]{2}$/.test(v) ? v : '';
};

export const localeList = (v: unknown): Locales => {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return {};
  const out: Locales = {};
  for (const [lang, entry] of Object.entries(v as Record<string, unknown>).slice(0, 8)) {
    if (!/^[a-z]{2}$/.test(lang) || !entry || typeof entry !== 'object') continue;
    const e = entry as Record<string, unknown>;
    const item: LocaleText = {};
    if (text(e.title, 120)) item.title = text(e.title, 120);
    if (text(e.summary, 400)) item.summary = text(e.summary, 400);
    if (text(e.description, 4000)) item.description = text(e.description, 4000);
    if (Object.keys(item).length) out[lang] = item;
  }
  return out;
};

export const localeText = (raw: string | undefined, lang: string, base: Required<LocaleText>): Required<LocaleText> => {
  if (!lang || lang === BASE_LANGUAGE) return base;
  let all: Locales = {};
  try {
    all = JSON.parse(raw || '{}') as Locales;
  } catch {
    return base;
  }
  const l = all[lang] ?? {};
  return { title: l.title || base.title, summary: l.summary || base.summary, description: l.description || base.description };
};

const toSkill = (r: Row, lang = '') => ({
  id: r.id,
  ...localeText(r.locales, lang, { title: r.title, summary: r.summary, description: r.description }),
  version: r.version,
  tags: JSON.parse(r.tags) as string[],
  docTypes: JSON.parse(r.doc_types || '[]') as string[],
  languages: JSON.parse(r.languages || '[]') as string[],
  author: r.author,
  size: r.size,
  files: r.files,
  sha256: r.sha256,
  updatedAt: r.updated_at,
});

export const text = (v: unknown, max: number) => (typeof v === 'string' ? v.trim().slice(0, max) : '');
const DOC_TYPE = /^[a-z][a-z0-9-]{0,31}$/;
export const docTypeList = (v: unknown) =>
  Array.isArray(v) ? [...new Set(v.map((t) => text(t, 32)).filter((t) => DOC_TYPE.test(t)))].slice(0, 12) : [];

const LANGUAGE = /^[a-z]{2}$/;
export const languageList = (v: unknown) =>
  Array.isArray(v) ? [...new Set(v.map((t) => text(t, 2).toLowerCase()).filter((t) => LANGUAGE.test(t)))].slice(0, 8) : [];

export const parseMeta = (raw: string | undefined): Meta | null => {
  if (!raw) return null;
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(decodeURIComponent(raw));
  } catch {
    return null;
  }
  const meta: Meta = {
    title: text(v.title, 120),
    summary: text(v.summary, 400),
    description: text(v.description, 4000),
    version: text(v.version, 32),
    tags: Array.isArray(v.tags) ? v.tags.map((t) => text(t, 40)).filter(Boolean).slice(0, 12) : [],
    author: text(v.author, 120),
    files: Number.isInteger(v.files) && (v.files as number) > 0 ? (v.files as number) : 0,
    docTypes: docTypeList(v.docTypes),
    languages: languageList(v.languages),
    locales: localeList(v.locales),
  };
  return meta.title && meta.summary && VERSION.test(meta.version) ? meta : null;
};

const objectKey = (id: string, version: string) => `market/skills/${id}/${version}.zip`;

export const market = new Hono<AppEnv>();

const forDocType = (docType: string) => (s: { docTypes: string[] }) => !docType || !s.docTypes.length || s.docTypes.includes(docType);
const forLanguage = (lang: string) => (s: { languages: string[] }) => !lang || !s.languages.length || s.languages.includes(lang);

market.get('/skills', async (c) => {
  const docType = (c.req.query('docType') ?? '').trim();
  const lang = requestLanguage(c);
  const q = (c.req.query('q') ?? '').trim().toLowerCase().slice(0, 80);
  const like = `%${q.replace(/[%_\\]/g, (m) => `\\${m}`)}%`;
  const { results } = q
    ? await c.env.DB.prepare(
        `SELECT * FROM market_skills
         WHERE lower(id) LIKE ?1 ESCAPE '\\' OR lower(title) LIKE ?1 ESCAPE '\\'
            OR lower(summary) LIKE ?1 ESCAPE '\\' OR lower(tags) LIKE ?1 ESCAPE '\\'
         ORDER BY updated_at DESC LIMIT ?2`,
      ).bind(like, LIST_LIMIT).all<Row>()
    : await c.env.DB.prepare('SELECT * FROM market_skills ORDER BY updated_at DESC LIMIT ?1').bind(LIST_LIMIT).all<Row>();
  c.header('cache-control', 'public, max-age=60');
  c.header('vary', 'x-officellm-lang');
  return c.json({ skills: results.map((r) => toSkill(r, lang)).filter(forDocType(docType)).filter(forLanguage((c.req.query('lang') ?? '').trim().toLowerCase())) });
});

market.get('/skills/:id', async (c) => {
  const row = await c.env.DB.prepare('SELECT * FROM market_skills WHERE id = ?1').bind(c.req.param('id')).first<Row>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  c.header('vary', 'x-officellm-lang');
  return c.json({ skill: toSkill(row, requestLanguage(c)) });
});

market.get('/skills/:id/archive', async (c) => {
  const row = await c.env.DB.prepare('SELECT * FROM market_skills WHERE id = ?1').bind(c.req.param('id')).first<Row>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  const obj = await c.env.BUCKET.get(row.object_key);
  if (!obj) return c.json({ error: 'archive_missing' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/zip',
      'content-length': String(obj.size),
      'content-disposition': `attachment; filename="${row.id}-${row.version}.zip"`,
      'cache-control': 'public, max-age=300',
      etag: obj.httpEtag,
      'x-skill-id': row.id,
      'x-skill-version': row.version,
      'x-skill-sha256': row.sha256,
    },
  });
});

export const marketAdmin = new Hono<AppEnv>();

export const requireAdmin: MiddlewareHandler<AppEnv> = async (c, next) => {
  const expected = c.env.ADMIN_TOKEN;
  if (!expected) return c.json({ error: 'not_found' }, 404);
  const header = c.req.header('authorization') ?? '';
  const token = header.startsWith('Bearer ') ? header.slice(7) : '';
  if (!token || !safeEqual(token, expected)) return c.json({ error: 'unauthorized' }, 401);
  await next();
};

marketAdmin.use('*', requireAdmin);

marketAdmin.put('/skills/:id', async (c) => {
  const id = c.req.param('id');
  if (!ID.test(id)) return c.json({ error: 'invalid_id' }, 400);
  const meta = parseMeta(c.req.header('x-skill-meta'));
  if (!meta) return c.json({ error: 'invalid_meta' }, 400);
  const declared = Number(c.req.header('content-length') ?? 0);
  if (declared > MAX_ARCHIVE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_ARCHIVE) return c.json({ error: 'invalid_archive' }, 400);
  const head = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
  if (!ZIP_MAGIC.every((b, i) => head[i] === b)) return c.json({ error: 'invalid_archive' }, 400);

  const sha256 = await sha256HexBytes(bytes);
  const key = objectKey(id, meta.version);
  await c.env.BUCKET.put(key, bytes, {
    httpMetadata: { contentType: 'application/zip' },
    customMetadata: { skill: id, version: meta.version, sha256 },
  });
  const previous = await c.env.DB.prepare('SELECT object_key FROM market_skills WHERE id = ?1').bind(id).first<{ object_key: string }>();
  const now = Date.now();
  await c.env.DB.prepare(
    `INSERT INTO market_skills (id, title, summary, description, version, tags, author, size, files, sha256, object_key, created_at, updated_at, doc_types, languages, locales)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14, ?15)
     ON CONFLICT (id) DO UPDATE SET title = excluded.title, summary = excluded.summary, description = excluded.description,
       version = excluded.version, tags = excluded.tags, author = excluded.author, size = excluded.size, files = excluded.files,
       sha256 = excluded.sha256, object_key = excluded.object_key, updated_at = excluded.updated_at, doc_types = excluded.doc_types, languages = excluded.languages, locales = excluded.locales`,
  ).bind(id, meta.title, meta.summary, meta.description, meta.version, JSON.stringify(meta.tags), meta.author,
    bytes.byteLength, meta.files, sha256, key, now, JSON.stringify(meta.docTypes), JSON.stringify(meta.languages), JSON.stringify(meta.locales)).run();
  if (previous && previous.object_key !== key) await c.env.BUCKET.delete(previous.object_key);

  const row = await c.env.DB.prepare('SELECT * FROM market_skills WHERE id = ?1').bind(id).first<Row>();
  return c.json({ skill: toSkill(row!) });
});

marketAdmin.delete('/skills/:id', async (c) => {
  const id = c.req.param('id');
  const row = await c.env.DB.prepare('SELECT object_key FROM market_skills WHERE id = ?1').bind(id).first<{ object_key: string }>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  await c.env.BUCKET.delete(row.object_key);
  await c.env.DB.prepare('DELETE FROM market_skills WHERE id = ?1').bind(id).run();
  return c.json({ ok: true });
});
