import { Hono } from 'hono';
import { sha256HexBytes } from '../crypto';
import type { AppEnv } from '../env';
import { MAX_ARCHIVE, VERSION, ZIP_MAGIC, requireAdmin, text } from './market';

const CHANNEL = /^[a-z][a-z0-9-]{0,31}$/;
const RANGE_PART = /^(\*|\d+(\.(\d+|x|\*)){0,2})$/;
const APP_VERSION = /^\d+(\.\d+){0,2}([-+][0-9A-Za-z.-]+)?$/;
const BUNDLE_ID = /^[0-9a-f-]{36}$/;
const SCAN_LIMIT = 200;

type Row = {
  id: string;
  channel: string;
  version: string;
  app_version: string;
  message: string;
  sha256: string;
  size: number;
  files: number;
  object_key: string;
  enabled: number;
  force: number;
  created_at: number;
};

type Db = D1Database;

export const fitsRange = (range: string, appVersion: string) => {
  const core = appVersion.split(/[-+]/)[0].split('.');
  return range
    .split(',')
    .map((r) => r.trim())
    .filter(Boolean)
    .some((r) => {
      if (r === '*') return true;
      const parts = r.split('.');
      for (let i = 0; i < parts.length; i++) {
        if (parts[i] === 'x' || parts[i] === '*') return true;
        if (parts[i] !== core[i]) return false;
      }
      return parts.length === core.length;
    });
};

export const validRange = (range: string) =>
  range.length > 0 && range.length <= 64 && range.split(',').every((r) => RANGE_PART.test(r.trim()));

const publicUrl = (c: { env: { PUBLIC_URL?: string }; req: { url: string } }) =>
  (c.env.PUBLIC_URL || new URL(c.req.url).origin).replace(/\/+$/, '');

const toPublic = (r: Row, base: string) => ({
  id: r.id,
  version: r.version,
  message: r.message,
  sha256: r.sha256,
  size: r.size,
  force: !!r.force,
  createdAt: r.created_at,
  url: `${base}/v1/app/bundles/${r.id}/archive`,
});

const toAdmin = (r: Row) => ({
  id: r.id,
  channel: r.channel,
  version: r.version,
  appVersion: r.app_version,
  message: r.message,
  sha256: r.sha256,
  size: r.size,
  files: r.files,
  enabled: !!r.enabled,
  force: !!r.force,
  createdAt: r.created_at,
});

const bundle = (db: Db, id: string) => db.prepare('SELECT * FROM app_bundles WHERE id = ?1').bind(id).first<Row>();

const activeId = async (db: Db, channel: string) =>
  (await db.prepare('SELECT active_id FROM bundle_channels WHERE channel = ?1').bind(channel).first<{ active_id: string | null }>())?.active_id ?? null;

const setActive = (db: Db, channel: string, id: string | null) =>
  db.prepare(
    `INSERT INTO bundle_channels (channel, active_id, updated_at) VALUES (?1, ?2, ?3)
     ON CONFLICT (channel) DO UPDATE SET active_id = excluded.active_id, updated_at = excluded.updated_at`,
  ).bind(channel, id, Date.now()).run();

const record = (db: Db, channel: string, action: string, id: string | null, detail = '') =>
  db.prepare('INSERT INTO bundle_events (channel, action, bundle_id, detail, at) VALUES (?1, ?2, ?3, ?4, ?5)')
    .bind(channel, action, id, detail, Date.now()).run();

const older = async (db: Db, channel: string, before: number) =>
  (await db.prepare(
    'SELECT * FROM app_bundles WHERE channel = ?1 AND enabled = 1 AND created_at <= ?2 ORDER BY created_at DESC, id DESC LIMIT ?3',
  ).bind(channel, before, SCAN_LIMIT).all<Row>()).results;

export const resolveTarget = async (db: Db, channel: string, appVersion: string) => {
  const id = await activeId(db, channel);
  if (!id) return null;
  const active = await bundle(db, id);
  if (!active) return null;
  return (await older(db, channel, active.created_at)).find((r) => fitsRange(r.app_version, appVersion)) ?? null;
};

export const appUpdates = new Hono<AppEnv>();

appUpdates.get('/update', async (c) => {
  const channel = c.req.query('channel') || 'stable';
  const appVersion = c.req.query('appVersion') ?? '';
  const current = c.req.query('bundleId') || null;
  if (!CHANNEL.test(channel) || !APP_VERSION.test(appVersion)) return c.json({ error: 'invalid_query' }, 400);
  const target = await resolveTarget(c.env.DB, channel, appVersion);
  let force = !!target?.force;
  if (current && current !== target?.id) {
    const mine = BUNDLE_ID.test(current) ? await bundle(c.env.DB, current) : null;
    if (!mine || !mine.enabled || !target || mine.created_at > target.created_at) force = true;
  }
  c.header('cache-control', 'no-store');
  return c.json({ channel, bundle: target ? toPublic(target, publicUrl(c)) : null, force });
});

appUpdates.get('/bundles/:id/archive', async (c) => {
  const id = c.req.param('id');
  if (!BUNDLE_ID.test(id)) return c.json({ error: 'not_found' }, 404);
  const row = await bundle(c.env.DB, id);
  if (!row || !row.enabled) return c.json({ error: 'not_found' }, 404);
  const obj = await c.env.BUCKET.get(row.object_key);
  if (!obj) return c.json({ error: 'archive_missing' }, 404);
  return new Response(obj.body, {
    headers: {
      'content-type': 'application/zip',
      'content-length': String(obj.size),
      'cache-control': 'public, max-age=31536000, immutable',
      etag: obj.httpEtag,
      'x-bundle-id': row.id,
      'x-bundle-sha256': row.sha256,
    },
  });
});

type PublishMeta = { channel: string; version: string; appVersion: string; message: string; files: number; force: boolean; activate: boolean };

export const parsePublishMeta = (raw: string | undefined): PublishMeta | null => {
  if (!raw) return null;
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(decodeURIComponent(raw)) as Record<string, unknown>;
  } catch {
    return null;
  }
  const channel = text(v.channel, 32) || 'stable';
  const version = text(v.version, 32);
  const appVersion = text(v.appVersion, 64) || '*';
  if (!CHANNEL.test(channel) || !VERSION.test(version) || !validRange(appVersion)) return null;
  return {
    channel,
    version,
    appVersion,
    message: text(v.message, 500),
    files: Number.isInteger(v.files) && (v.files as number) >= 0 ? (v.files as number) : 0,
    force: v.force === true,
    activate: v.activate === true,
  };
};

export const bundlesAdmin = new Hono<AppEnv>();

bundlesAdmin.use('*', requireAdmin);

bundlesAdmin.get('/bundles', async (c) => {
  const channel = c.req.query('channel');
  const { results } = channel
    ? await c.env.DB.prepare('SELECT * FROM app_bundles WHERE channel = ?1 ORDER BY created_at DESC LIMIT ?2').bind(channel, SCAN_LIMIT).all<Row>()
    : await c.env.DB.prepare('SELECT * FROM app_bundles ORDER BY created_at DESC LIMIT ?1').bind(SCAN_LIMIT).all<Row>();
  const channels = (await c.env.DB.prepare('SELECT channel, active_id, updated_at FROM bundle_channels ORDER BY channel')
    .all<{ channel: string; active_id: string | null; updated_at: number }>()).results;
  return c.json({
    channels: channels.map((r) => ({ channel: r.channel, activeId: r.active_id, updatedAt: r.updated_at })),
    bundles: results.map(toAdmin),
  });
});

bundlesAdmin.put('/bundles', async (c) => {
  const meta = parsePublishMeta(c.req.header('x-bundle-meta'));
  if (!meta) return c.json({ error: 'invalid_meta' }, 400);
  const declared = Number(c.req.header('content-length') ?? 0);
  if (declared > MAX_ARCHIVE) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (!bytes.byteLength || bytes.byteLength > MAX_ARCHIVE) return c.json({ error: 'invalid_archive' }, 400);
  const head = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
  if (!ZIP_MAGIC.every((b, i) => head[i] === b)) return c.json({ error: 'invalid_archive' }, 400);
  const taken = await c.env.DB.prepare('SELECT id FROM app_bundles WHERE channel = ?1 AND version = ?2').bind(meta.channel, meta.version).first();
  if (taken) return c.json({ error: 'version_exists' }, 409);

  const id = crypto.randomUUID();
  const sha256 = await sha256HexBytes(bytes);
  const key = `app-bundles/${meta.channel}/${id}.zip`;
  await c.env.BUCKET.put(key, bytes, {
    httpMetadata: { contentType: 'application/zip' },
    customMetadata: { bundle: id, channel: meta.channel, version: meta.version, sha256 },
  });
  const last = await c.env.DB.prepare('SELECT MAX(created_at) AS m FROM app_bundles WHERE channel = ?1').bind(meta.channel).first<{ m: number | null }>();
  const createdAt = Math.max(Date.now(), (last?.m ?? 0) + 1);
  await c.env.DB.prepare(
    `INSERT INTO app_bundles (id, channel, version, app_version, message, sha256, size, files, object_key, enabled, force, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?11)`,
  ).bind(id, meta.channel, meta.version, meta.appVersion, meta.message, sha256, bytes.byteLength, meta.files, key, meta.force ? 1 : 0, createdAt).run();
  await record(c.env.DB, meta.channel, 'publish', id, meta.version);
  if (meta.activate) {
    await setActive(c.env.DB, meta.channel, id);
    await record(c.env.DB, meta.channel, 'activate', id, meta.version);
  }
  return c.json({ bundle: toAdmin((await bundle(c.env.DB, id))!), active: meta.activate });
});

bundlesAdmin.patch('/bundles/:id', async (c) => {
  const row = await bundle(c.env.DB, c.req.param('id'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  const body = (await c.req.json().catch(() => null)) as Record<string, unknown> | null;
  if (!body) return c.json({ error: 'invalid_body' }, 400);
  const next = { ...row };
  if (typeof body.enabled === 'boolean') next.enabled = body.enabled ? 1 : 0;
  if (typeof body.force === 'boolean') next.force = body.force ? 1 : 0;
  if (typeof body.message === 'string') next.message = text(body.message, 500);
  if (typeof body.appVersion === 'string') {
    if (!validRange(body.appVersion.trim())) return c.json({ error: 'invalid_app_version' }, 400);
    next.app_version = body.appVersion.trim();
  }
  if (!next.enabled && row.enabled && (await activeId(c.env.DB, row.channel)) === row.id) return c.json({ error: 'bundle_active' }, 409);
  await c.env.DB.prepare('UPDATE app_bundles SET enabled = ?2, force = ?3, message = ?4, app_version = ?5 WHERE id = ?1')
    .bind(row.id, next.enabled, next.force, next.message, next.app_version).run();
  const changed = (['enabled', 'force', 'message', 'app_version'] as const).filter((k) => next[k] !== row[k]);
  if (changed.length) await record(c.env.DB, row.channel, 'update', row.id, changed.join(','));
  return c.json({ bundle: toAdmin((await bundle(c.env.DB, row.id))!) });
});

bundlesAdmin.delete('/bundles/:id', async (c) => {
  const row = await bundle(c.env.DB, c.req.param('id'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  if ((await activeId(c.env.DB, row.channel)) === row.id) return c.json({ error: 'bundle_active' }, 409);
  await c.env.BUCKET.delete(row.object_key);
  await c.env.DB.prepare('DELETE FROM app_bundles WHERE id = ?1').bind(row.id).run();
  await record(c.env.DB, row.channel, 'delete', row.id, row.version);
  return c.json({ ok: true });
});

bundlesAdmin.post('/channels/:channel/active', async (c) => {
  const channel = c.req.param('channel');
  if (!CHANNEL.test(channel)) return c.json({ error: 'invalid_channel' }, 400);
  const body = (await c.req.json().catch(() => null)) as { id?: unknown } | null;
  if (!body || (body.id !== null && typeof body.id !== 'string')) return c.json({ error: 'invalid_body' }, 400);
  if (body.id === null) {
    await setActive(c.env.DB, channel, null);
    await record(c.env.DB, channel, 'builtin', null);
    return c.json({ channel, activeId: null });
  }
  const row = await bundle(c.env.DB, body.id as string);
  if (!row || row.channel !== channel) return c.json({ error: 'not_found' }, 404);
  if (!row.enabled) return c.json({ error: 'bundle_disabled' }, 409);
  await setActive(c.env.DB, channel, row.id);
  await record(c.env.DB, channel, 'activate', row.id, row.version);
  return c.json({ channel, activeId: row.id });
});

bundlesAdmin.post('/channels/:channel/rollback', async (c) => {
  const channel = c.req.param('channel');
  const id = CHANNEL.test(channel) ? await activeId(c.env.DB, channel) : null;
  const active = id ? await bundle(c.env.DB, id) : null;
  if (!active) return c.json({ error: 'nothing_to_rollback' }, 409);
  const previous = (await older(c.env.DB, channel, active.created_at - 1))[0] ?? null;
  await setActive(c.env.DB, channel, previous?.id ?? null);
  await record(c.env.DB, channel, 'rollback', previous?.id ?? null, `${active.version} -> ${previous?.version ?? 'builtin'}`);
  return c.json({ channel, activeId: previous?.id ?? null, from: active.id });
});

bundlesAdmin.get('/events', async (c) => {
  const channel = c.req.query('channel');
  const { results } = channel
    ? await c.env.DB.prepare('SELECT * FROM bundle_events WHERE channel = ?1 ORDER BY id DESC LIMIT 100').bind(channel).all()
    : await c.env.DB.prepare('SELECT * FROM bundle_events ORDER BY id DESC LIMIT 100').all();
  return c.json({ events: results });
});
