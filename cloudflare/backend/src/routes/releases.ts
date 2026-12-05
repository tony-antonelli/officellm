import { Hono } from 'hono';
import { sha256HexBytes } from '../crypto';
import type { AppEnv } from '../env';
import { requireAdmin, text } from './market';

const CHANNEL = /^[a-z][a-z0-9-]{0,31}$/;
const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]{1,32})?$/;
const TARGET = /^(darwin|windows|linux)-(aarch64|x86_64|i686|armv7)$/;
const FILE = /^[0-9A-Za-z][0-9A-Za-z._ -]{0,127}$/;
const ID = /^[0-9a-f-]{36}$/;
export const MAX_RELEASE = 95 * 1024 * 1024;
const MAX_SIGNATURE = 2048;
const SCAN_LIMIT = 200;

type Row = {
  id: string;
  channel: string;
  version: string;
  target: string;
  notes: string;
  signature: string;
  file_name: string;
  sha256: string;
  size: number;
  object_key: string;
  enabled: number;
  created_at: number;
};

const parts = (v: string) => {
  const [core, pre = ''] = v.split('-', 2);
  return { core: core.split('.').map(Number), pre };
};

export const compareVersions = (a: string, b: string) => {
  const x = parts(a);
  const y = parts(b);
  for (let i = 0; i < 3; i++) {
    const d = (x.core[i] ?? 0) - (y.core[i] ?? 0);
    if (d) return Math.sign(d);
  }
  if (x.pre === y.pre) return 0;
  if (!x.pre) return 1;
  if (!y.pre) return -1;
  return x.pre < y.pre ? -1 : 1;
};

const publicUrl = (c: { env: { PUBLIC_URL?: string }; req: { url: string } }) =>
  (c.env.PUBLIC_URL || new URL(c.req.url).origin).replace(/\/+$/, '');

const toAdmin = (r: Row) => ({
  id: r.id,
  channel: r.channel,
  version: r.version,
  target: r.target,
  notes: r.notes,
  fileName: r.file_name,
  sha256: r.sha256,
  size: r.size,
  enabled: !!r.enabled,
  createdAt: r.created_at,
});

const release = (db: D1Database, id: string) => db.prepare('SELECT * FROM app_releases WHERE id = ?1').bind(id).first<Row>();

export const latest = async (db: D1Database, channel: string, target: string) => {
  const { results } = await db
    .prepare('SELECT * FROM app_releases WHERE channel = ?1 AND target = ?2 AND enabled = 1 ORDER BY created_at DESC LIMIT ?3')
    .bind(channel, target, SCAN_LIMIT)
    .all<Row>();
  return results.reduce<Row | null>((best, r) => (!best || compareVersions(r.version, best.version) > 0 ? r : best), null);
};

export const appReleases = new Hono<AppEnv>();

appReleases.get('/release/:target/:current', async (c) => {
  const target = c.req.param('target');
  const current = c.req.param('current');
  const channel = c.req.query('channel') || 'stable';
  if (!TARGET.test(target) || !SEMVER.test(current) || !CHANNEL.test(channel)) return c.json({ error: 'invalid_query' }, 400);
  c.header('cache-control', 'no-store');
  const best = await latest(c.env.DB, channel, target);
  if (!best || compareVersions(best.version, current) <= 0) return c.body(null, 204);
  return c.json({
    version: best.version,
    notes: best.notes,
    pub_date: new Date(best.created_at).toISOString(),
    url: `${publicUrl(c)}/v1/app/releases/${best.id}/${encodeURIComponent(best.file_name)}`,
    signature: best.signature,
  });
});

appReleases.get('/releases/:id/:file', async (c) => {
  const id = c.req.param('id');
  if (!ID.test(id)) return c.json({ error: 'not_found' }, 404);
  const row = await release(c.env.DB, id);
  if (!row || !row.enabled) return c.json({ error: 'not_found' }, 404);
  const obj = await c.env.BUCKET.get(row.object_key);
  if (!obj) return c.json({ error: 'file_missing' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/octet-stream',
      'content-length': String(obj.size),
      'content-disposition': `attachment; filename="${row.file_name}"`,
      'cache-control': 'public, max-age=31536000, immutable',
      etag: obj.httpEtag,
      'x-release-sha256': row.sha256,
    },
  });
});

type Meta = { channel: string; version: string; target: string; notes: string; signature: string; fileName: string };

export const parseReleaseMeta = (raw: string | undefined): Meta | null => {
  if (!raw) return null;
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(decodeURIComponent(raw)) as Record<string, unknown>;
  } catch {
    return null;
  }
  const meta = {
    channel: text(v.channel, 32) || 'stable',
    version: text(v.version, 48),
    target: text(v.target, 32),
    notes: text(v.notes, 4000),
    signature: text(v.signature, MAX_SIGNATURE + 1),
    fileName: text(v.fileName, 128),
  };
  if (!CHANNEL.test(meta.channel) || !SEMVER.test(meta.version) || !TARGET.test(meta.target) || !FILE.test(meta.fileName)) return null;
  if (!meta.signature || meta.signature.length > MAX_SIGNATURE) return null;
  return meta;
};

export const releasesAdmin = new Hono<AppEnv>();

releasesAdmin.use('*', requireAdmin);

releasesAdmin.get('/releases', async (c) => {
  const channel = c.req.query('channel');
  const { results } = channel
    ? await c.env.DB.prepare('SELECT * FROM app_releases WHERE channel = ?1 ORDER BY created_at DESC LIMIT ?2').bind(channel, SCAN_LIMIT).all<Row>()
    : await c.env.DB.prepare('SELECT * FROM app_releases ORDER BY created_at DESC LIMIT ?1').bind(SCAN_LIMIT).all<Row>();
  return c.json({ releases: results.map(toAdmin) });
});

releasesAdmin.put('/releases', async (c) => {
  const meta = parseReleaseMeta(c.req.header('x-release-meta'));
  if (!meta) return c.json({ error: 'invalid_meta' }, 400);
  const declared = Number(c.req.header('content-length') ?? 0);
  if (declared > MAX_RELEASE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_RELEASE) return c.json({ error: 'invalid_file' }, 400);
  const taken = await c.env.DB.prepare('SELECT id FROM app_releases WHERE channel = ?1 AND version = ?2 AND target = ?3')
    .bind(meta.channel, meta.version, meta.target).first();
  if (taken) return c.json({ error: 'version_exists' }, 409);

  const id = crypto.randomUUID();
  const sha256 = await sha256HexBytes(bytes);
  const key = `app-releases/${meta.channel}/${meta.target}/${id}`;
  await c.env.BUCKET.put(key, bytes, {
    httpMetadata: { contentType: 'application/octet-stream' },
    customMetadata: { release: id, channel: meta.channel, version: meta.version, target: meta.target, sha256 },
  });
  await c.env.DB.prepare(
    `INSERT INTO app_releases (id, channel, version, target, notes, signature, file_name, sha256, size, object_key, enabled, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11)`,
  ).bind(id, meta.channel, meta.version, meta.target, meta.notes, meta.signature, meta.fileName, sha256, bytes.byteLength, key, Date.now()).run();
  return c.json({ release: toAdmin((await release(c.env.DB, id))!) });
});

releasesAdmin.patch('/releases/:id', async (c) => {
  const row = await release(c.env.DB, c.req.param('id'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  const body = (await c.req.json().catch(() => null)) as Record<string, unknown> | null;
  if (!body) return c.json({ error: 'invalid_body' }, 400);
  const enabled = typeof body.enabled === 'boolean' ? (body.enabled ? 1 : 0) : row.enabled;
  const notes = typeof body.notes === 'string' ? text(body.notes, 4000) : row.notes;
  await c.env.DB.prepare('UPDATE app_releases SET enabled = ?2, notes = ?3 WHERE id = ?1').bind(row.id, enabled, notes).run();
  return c.json({ release: toAdmin((await release(c.env.DB, row.id))!) });
});

releasesAdmin.delete('/releases/:id', async (c) => {
  const row = await release(c.env.DB, c.req.param('id'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  await c.env.BUCKET.delete(row.object_key);
  await c.env.DB.prepare('DELETE FROM app_releases WHERE id = ?1').bind(row.id).run();
  return c.json({ ok: true });
});
