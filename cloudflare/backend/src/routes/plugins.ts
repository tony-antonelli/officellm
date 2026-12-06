import { Hono } from 'hono';
import { sha256HexBytes } from '../crypto';
import type { AppEnv } from '../env';
import { ID, VERSION, ZIP_MAGIC, languageList, localeList, localeText, requestLanguage, requireAdmin, text, type Locales } from './market';

export const MAX_PLUGIN_ARCHIVE = 95 * 1024 * 1024;
export const MAX_PLUGIN_TOTAL = 4 * 1024 * 1024 * 1024;
export const MAX_PLUGIN_PARTS = 100;
const SHA256 = /^[0-9a-f]{64}$/;
export const PLATFORM = /^(any|[a-z0-9]+-[a-z0-9_]+)$/;
const LIST_LIMIT = 200;

type Row = {
  id: string;
  title: string;
  summary: string;
  description: string;
  version: string;
  tags: string;
  languages: string;
  locales?: string;
  author: string;
  files: number;
  created_at: number;
  updated_at: number;
};

type Archive = {
  plugin_id: string;
  platform: string;
  version: string;
  size: number;
  sha256: string;
  object_key: string;
  updated_at: number;
};

type Meta = {
  title: string;
  summary: string;
  description: string;
  version: string;
  tags: string[];
  languages: string[];
  locales: Locales;
  author: string;
  files: number;
};

export const parsePluginMeta = (raw: string | undefined): Meta | null => {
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
    languages: languageList(v.languages),
    author: text(v.author, 120),
    files: Number.isInteger(v.files) && (v.files as number) > 0 ? (v.files as number) : 0,
    locales: localeList(v.locales),
  };
  return meta.title && meta.summary && VERSION.test(meta.version) ? meta : null;
};

const objectKey = (id: string, platform: string, version: string) => `market/plugins/${id}/${platform}/${version}.zip`;

const current = (row: Row, archives: Archive[]) => archives.filter((a) => a.plugin_id === row.id && a.version === row.version);

const toPlugin = (row: Row, archives: Archive[], lang = '') => {
  const live = current(row, archives);
  return {
    id: row.id,
    ...localeText(row.locales, lang, { title: row.title, summary: row.summary, description: row.description }),
    version: row.version,
    tags: JSON.parse(row.tags) as string[],
    languages: JSON.parse(row.languages || '[]') as string[],
    author: row.author,
    files: row.files,
    platforms: live.map((a) => a.platform).sort(),
    size: live.length ? Math.min(...live.map((a) => a.size)) : 0,
    updatedAt: row.updated_at,
  };
};

const forLanguage = (lang: string) => (p: { languages: string[] }) => !lang || !p.languages.length || p.languages.includes(lang);
const forPlatform = (platform: string) => (p: { platforms: string[] }) =>
  !platform || p.platforms.includes('any') || p.platforms.includes(platform);

export const plugins = new Hono<AppEnv>();

plugins.get('/plugins', async (c) => {
  const lang = requestLanguage(c);
  const platform = (c.req.query('platform') ?? '').trim();
  const q = (c.req.query('q') ?? '').trim().toLowerCase().slice(0, 80);
  const like = `%${q.replace(/[%_\\]/g, (m) => `\\${m}`)}%`;
  const { results } = q
    ? await c.env.DB.prepare(
        `SELECT * FROM market_plugins
         WHERE lower(id) LIKE ?1 ESCAPE '\\' OR lower(title) LIKE ?1 ESCAPE '\\'
            OR lower(summary) LIKE ?1 ESCAPE '\\' OR lower(tags) LIKE ?1 ESCAPE '\\'
         ORDER BY updated_at DESC LIMIT ?2`,
      ).bind(like, LIST_LIMIT).all<Row>()
    : await c.env.DB.prepare('SELECT * FROM market_plugins ORDER BY updated_at DESC LIMIT ?1').bind(LIST_LIMIT).all<Row>();
  const { results: archives } = await c.env.DB.prepare('SELECT * FROM market_plugin_archives').all<Archive>();
  c.header('cache-control', 'public, max-age=60');
  c.header('vary', 'x-officellm-lang');
  return c.json({
    plugins: results
      .map((r) => toPlugin(r, archives, lang))
      .filter((p) => p.platforms.length)
      .filter(forLanguage((c.req.query('lang') ?? '').trim().toLowerCase()))
      .filter(forPlatform(platform)),
  });
});

const load = async (env: AppEnv['Bindings'], id: string) => {
  const row = await env.DB.prepare('SELECT * FROM market_plugins WHERE id = ?1').bind(id).first<Row>();
  if (!row) return null;
  const { results } = await env.DB.prepare('SELECT * FROM market_plugin_archives WHERE plugin_id = ?1').bind(id).all<Archive>();
  return { row, archives: results };
};

plugins.get('/plugins/:id', async (c) => {
  const found = await load(c.env, c.req.param('id'));
  if (!found) return c.json({ error: 'not_found' }, 404);
  c.header('vary', 'x-officellm-lang');
  return c.json({ plugin: toPlugin(found.row, found.archives, requestLanguage(c)) });
});

plugins.get('/plugins/:id/archive', async (c) => {
  const found = await load(c.env, c.req.param('id'));
  if (!found) return c.json({ error: 'not_found' }, 404);
  const want = (c.req.query('platform') ?? '').trim();
  const live = current(found.row, found.archives);
  const pick = live.find((a) => want && a.platform === want) ?? live.find((a) => a.platform === 'any');
  if (!pick) return c.json({ error: 'no_build', platforms: live.map((a) => a.platform) }, 404);
  const obj = await c.env.BUCKET.get(pick.object_key);
  if (!obj) return c.json({ error: 'archive_missing' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/zip',
      'content-length': String(obj.size),
      'content-disposition': `attachment; filename="${found.row.id}-${pick.version}-${pick.platform}.zip"`,
      'cache-control': 'public, max-age=300',
      etag: obj.httpEtag,
      'x-plugin-id': found.row.id,
      'x-plugin-version': pick.version,
      'x-plugin-platform': pick.platform,
      'x-plugin-sha256': pick.sha256,
    },
  });
});

export const pluginsAdmin = new Hono<AppEnv>();

pluginsAdmin.use('/plugins/*', requireAdmin);

pluginsAdmin.put('/plugins/:id', async (c) => {
  const id = c.req.param('id');
  if (!ID.test(id)) return c.json({ error: 'invalid_id' }, 400);
  const platform = (c.req.query('platform') ?? 'any').trim();
  if (!PLATFORM.test(platform)) return c.json({ error: 'invalid_platform' }, 400);
  const meta = parsePluginMeta(c.req.header('x-plugin-meta'));
  if (!meta) return c.json({ error: 'invalid_meta' }, 400);
  const declared = Number(c.req.header('content-length') ?? 0);
  if (declared > MAX_PLUGIN_ARCHIVE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_PLUGIN_ARCHIVE) return c.json({ error: 'invalid_archive' }, 400);
  const head = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
  if (!ZIP_MAGIC.every((b, i) => head[i] === b)) return c.json({ error: 'invalid_archive' }, 400);

  const sha256 = await sha256HexBytes(bytes);
  const key = objectKey(id, platform, meta.version);
  await c.env.BUCKET.put(key, bytes, {
    httpMetadata: { contentType: 'application/zip' },
    customMetadata: { plugin: id, platform, version: meta.version, sha256 },
  });
  return c.json(await record(c.env, id, platform, meta, key, bytes.byteLength, sha256));
});

const record = async (env: AppEnv['Bindings'], id: string, platform: string, meta: Meta, key: string, size: number, sha256: string) => {
  const now = Date.now();
  await env.DB.prepare(
    `INSERT INTO market_plugins (id, title, summary, description, version, tags, languages, author, files, created_at, updated_at, locales)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)
     ON CONFLICT (id) DO UPDATE SET title = excluded.title, summary = excluded.summary, description = excluded.description,
       version = excluded.version, tags = excluded.tags, languages = excluded.languages, author = excluded.author,
       files = excluded.files, updated_at = excluded.updated_at, locales = excluded.locales`,
  ).bind(id, meta.title, meta.summary, meta.description, meta.version, JSON.stringify(meta.tags), JSON.stringify(meta.languages),
    meta.author, meta.files, now, JSON.stringify(meta.locales)).run();

  const { results: old } = await env.DB.prepare('SELECT * FROM market_plugin_archives WHERE plugin_id = ?1').bind(id).all<Archive>();
  const stale = old.filter((a) => a.object_key !== key && (a.platform === platform || a.version !== meta.version));
  for (const a of stale) {
    await env.BUCKET.delete(a.object_key);
    await env.DB.prepare('DELETE FROM market_plugin_archives WHERE plugin_id = ?1 AND platform = ?2').bind(id, a.platform).run();
  }
  await env.DB.prepare(
    `INSERT INTO market_plugin_archives (plugin_id, platform, version, size, sha256, object_key, updated_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
     ON CONFLICT (plugin_id, platform) DO UPDATE SET version = excluded.version, size = excluded.size, sha256 = excluded.sha256,
       object_key = excluded.object_key, updated_at = excluded.updated_at`,
  ).bind(id, platform, meta.version, size, sha256, key, now).run();

  const found = await load(env, id);
  return { plugin: toPlugin(found!.row, found!.archives) };
};

const target = (c: { req: { param: (k: string) => string; query: (k: string) => string | undefined } }) => {
  const id = c.req.param('id');
  const platform = (c.req.query('platform') ?? 'any').trim();
  const version = (c.req.query('version') ?? '').trim();
  if (!ID.test(id) || !PLATFORM.test(platform) || !VERSION.test(version)) return null;
  return { id, platform, version, key: objectKey(id, platform, version) };
};

pluginsAdmin.post('/plugins/:id/uploads', async (c) => {
  const t = target(c);
  if (!t) return c.json({ error: 'invalid_target' }, 400);
  const up = await c.env.BUCKET.createMultipartUpload(t.key, { httpMetadata: { contentType: 'application/zip' } });
  return c.json({ uploadId: up.uploadId, key: t.key });
});

pluginsAdmin.put('/plugins/:id/uploads/:upload/:part', async (c) => {
  const t = target(c);
  if (!t) return c.json({ error: 'invalid_target' }, 400);
  const part = Number(c.req.param('part'));
  if (!Number.isInteger(part) || part < 1 || part > MAX_PLUGIN_PARTS) return c.json({ error: 'invalid_part' }, 400);
  const declared = Number(c.req.header('content-length') ?? 0);
  if (declared > MAX_PLUGIN_ARCHIVE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_PLUGIN_ARCHIVE) return c.json({ error: 'invalid_part' }, 400);
  const up = c.env.BUCKET.resumeMultipartUpload(t.key, c.req.param('upload'));
  const done = await up.uploadPart(part, bytes);
  return c.json({ partNumber: done.partNumber, etag: done.etag });
});

pluginsAdmin.post('/plugins/:id/uploads/:upload/complete', async (c) => {
  const t = target(c);
  if (!t) return c.json({ error: 'invalid_target' }, 400);
  const meta = parsePluginMeta(c.req.header('x-plugin-meta'));
  if (!meta || meta.version !== t.version) return c.json({ error: 'invalid_meta' }, 400);
  const body = await c.req.json<{ parts?: { partNumber: number; etag: string }[]; sha256?: string }>().catch(() => null);
  const parts = body?.parts ?? [];
  const sha256 = (body?.sha256 ?? '').toLowerCase();
  if (!parts.length || parts.length > MAX_PLUGIN_PARTS || !SHA256.test(sha256)) return c.json({ error: 'invalid_parts' }, 400);
  const up = c.env.BUCKET.resumeMultipartUpload(t.key, c.req.param('upload'));
  const obj = await up.complete(parts.map((p) => ({ partNumber: Number(p.partNumber), etag: String(p.etag) })));
  if (obj.size > MAX_PLUGIN_TOTAL) {
    await c.env.BUCKET.delete(t.key);
    return c.json({ error: 'too_large' }, 413);
  }
  const head = await c.env.BUCKET.get(t.key, { range: { offset: 0, length: 4 } });
  const magic = head ? new Uint8Array(await head.arrayBuffer()) : new Uint8Array();
  if (!ZIP_MAGIC.every((b, i) => magic[i] === b)) {
    await c.env.BUCKET.delete(t.key);
    return c.json({ error: 'invalid_archive' }, 400);
  }
  return c.json(await record(c.env, t.id, t.platform, meta, t.key, obj.size, sha256));
});

pluginsAdmin.delete('/plugins/:id/uploads/:upload', async (c) => {
  const t = target(c);
  if (!t) return c.json({ error: 'invalid_target' }, 400);
  await c.env.BUCKET.resumeMultipartUpload(t.key, c.req.param('upload')).abort();
  return c.json({ ok: true });
});

pluginsAdmin.delete('/plugins/:id/archive', async (c) => {
  const id = c.req.param('id');
  const platform = (c.req.query('platform') ?? '').trim();
  const row = await c.env.DB.prepare('SELECT object_key FROM market_plugin_archives WHERE plugin_id = ?1 AND platform = ?2')
    .bind(id, platform).first<{ object_key: string }>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  await c.env.BUCKET.delete(row.object_key);
  await c.env.DB.prepare('DELETE FROM market_plugin_archives WHERE plugin_id = ?1 AND platform = ?2').bind(id, platform).run();
  return c.json({ ok: true });
});

pluginsAdmin.delete('/plugins/:id', async (c) => {
  const id = c.req.param('id');
  const found = await load(c.env, id);
  if (!found) return c.json({ error: 'not_found' }, 404);
  for (const a of found.archives) await c.env.BUCKET.delete(a.object_key);
  await c.env.DB.prepare('DELETE FROM market_plugin_archives WHERE plugin_id = ?1').bind(id).run();
  await c.env.DB.prepare('DELETE FROM market_plugins WHERE id = ?1').bind(id).run();
  return c.json({ ok: true });
});
