import { Hono, type Context } from 'hono';
import { randomToken, sha256Hex, sha256HexBytes } from '../crypto';
import type { AppEnv, Bindings } from '../env';
import { requireUser } from '../sessions';
import { listEvents, recordEvents, versionEvents } from '../events';
import { limitsFor, maxUpload } from '../limits';
import { BUILD_SANDBOX, BUILD_TYPES, SHARE_PREFIX, buildKey, describeBuild, describeShare, readBuild, readShare } from '../shares';
import { deliver, parseMentions, plainBody, sendInviteMail, type Notice } from '../notify';

export type Role = 'owner' | 'editor' | 'commenter' | 'viewer';

const RANK: Record<Role, number> = { viewer: 0, commenter: 1, editor: 2, owner: 3 };
const INVITE_ROLES: Role[] = ['editor', 'commenter', 'viewer'];
const INVITE_PREFIX = 'inv_';
const INVITE_DAYS = 7;
const EMAIL = /^[^\s@]{1,64}@[^\s@]{1,190}\.[^\s@]{2,}$/;
const cleanEmail = (v: unknown) => (typeof v === 'string' ? v.trim().toLowerCase() : '');
const MAX_FILES = 5000;
const MAX_FILES_JSON = 1_500_000;
const MAX_META_JSON = 256 * 1024;
const MAX_QUERY_HASHES = 1000;
const LIST_LIMIT = 1000;
const HASH = /^[0-9a-f]{64}$/;
const GZIP = 'gzip';

type ProjectRow = { id: string; owner_id: string; name: string; kind: string; head: string | null; created_at: number; updated_at: number };
type VersionRow = { id: string; parent: string | null; author_id: string | null; author_name: string | null; message: string; meta: string; files: string; file_count: number; created_at: number };
type Ctx = Context<AppEnv>;

const blobKey = (projectId: string, hash: string) => `projects/${projectId}/blobs/${hash}`;


const validPath = (p: string) =>
  p.length > 0
  && p.length <= 512
  && !p.startsWith('/')
  && !p.includes('\\')
  && !/[\u0000-\u001f]/.test(p)
  && p.split('/').every((s) => s !== '' && s !== '.' && s !== '..');

const cleanName = (v: unknown) => (typeof v === 'string' ? v.trim().slice(0, 120) : '');

const describeProject = (p: ProjectRow, role: Role) => ({
  id: p.id,
  name: p.name,
  kind: p.kind,
  head: p.head,
  role,
  createdAt: p.created_at,
  updatedAt: p.updated_at,
});

const describeVersion = (v: VersionRow, withFiles: boolean) => ({
  id: v.id,
  parent: v.parent,
  author: v.author_id ? { id: v.author_id, name: v.author_name ?? '' } : null,
  message: v.message,
  meta: JSON.parse(v.meta),
  fileCount: v.file_count,
  createdAt: v.created_at,
  ...(withFiles ? { files: JSON.parse(v.files) } : {}),
});

async function access(c: Ctx, need: Role): Promise<{ project: ProjectRow; role: Role } | Response> {
  const id = c.req.param('id') ?? '';
  const row = await c.env.DB.prepare(
    'SELECT p.*, m.role AS role FROM projects p JOIN project_members m ON m.project_id = p.id AND m.user_id = ? WHERE p.id = ?',
  ).bind(c.get('user').id, id).first<ProjectRow & { role: Role }>();
  if (!row) return c.json({ error: 'not_found' }, 404);
  if (RANK[row.role] < RANK[need]) return c.json({ error: 'forbidden', role: row.role }, 403);
  const { role, ...project } = row;
  return { project, role };
}

async function readVersion(env: Bindings, projectId: string, versionId: string, withFiles: boolean) {
  const row = await env.DB.prepare(
    'SELECT v.*, u.name AS author_name FROM project_versions v LEFT JOIN users u ON u.id = v.author_id WHERE v.project_id = ? AND v.id = ?',
  ).bind(projectId, versionId).first<VersionRow>();
  return row ? describeVersion(row, withFiles) : null;
}

export async function deleteProjectData(env: Bindings, projectId: string) {
  const prefix = `projects/${projectId}/`;
  let cursor: string | undefined;
  do {
    const page = await env.BUCKET.list({ prefix, cursor, limit: LIST_LIMIT });
    if (page.objects.length) await env.BUCKET.delete(page.objects.map((o) => o.key));
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  await env.DB.prepare('DELETE FROM projects WHERE id = ?').bind(projectId).run();
}

export async function deleteOwnedProjects(env: Bindings, userId: string) {
  const owned = await env.DB.prepare('SELECT id FROM projects WHERE owner_id = ?').bind(userId).all<{ id: string }>();
  for (const p of owned.results) await deleteProjectData(env, p.id);
}

export type Retention = { recent: number; days: number; slack: number; graceMs: number };

export const RETENTION: Retention = { recent: 50, days: 30, slack: 10, graceMs: 60 * 60 * 1000 };

const DAY_MS = 86_400_000;

export function keptVersions(rows: { id: string; created_at: number }[], now: number, r: Retention) {
  const sorted = [...rows].sort((x, y) => y.created_at - x.created_at);
  const keep = new Set(sorted.slice(0, r.recent).map((v) => v.id));
  const days = new Set<number>();
  for (const v of sorted) {
    if (now - v.created_at > r.days * DAY_MS) break;
    const day = Math.floor(v.created_at / DAY_MS);
    if (!days.has(day)) {
      days.add(day);
      keep.add(v.id);
    }
  }
  return keep;
}

export async function pruneProject(env: Bindings, projectId: string, r: Retention = RETENTION, now = Date.now()) {
  const versions = await env.DB.prepare('SELECT id, created_at FROM project_versions WHERE project_id = ?')
    .bind(projectId).all<{ id: string; created_at: number }>();
  const keep = keptVersions(versions.results, now, r);
  const drop = versions.results.filter((v) => !keep.has(v.id)).map((v) => v.id);
  for (let i = 0; i < drop.length; i += 90) {
    const part = drop.slice(i, i + 90);
    await env.DB.prepare(`DELETE FROM project_versions WHERE project_id = ? AND id IN (${part.map(() => '?').join(',')})`)
      .bind(projectId, ...part).run();
  }
  const used = new Set<string>();
  const kept = await env.DB.prepare('SELECT files FROM project_versions WHERE project_id = ?').bind(projectId).all<{ files: string }>();
  for (const row of kept.results) {
    for (const h of Object.values(JSON.parse(row.files) as Record<string, string>)) used.add(h);
  }
  const blobs = await env.DB.prepare('SELECT sha256 FROM project_blobs WHERE project_id = ? AND created_at < ?')
    .bind(projectId, now - r.graceMs).all<{ sha256: string }>();
  const orphans = blobs.results.map((b) => b.sha256).filter((h) => !used.has(h));
  for (let i = 0; i < orphans.length; i += 90) {
    const part = orphans.slice(i, i + 90);
    await env.BUCKET.delete(part.map((h) => blobKey(projectId, h)));
    await env.DB.prepare(`DELETE FROM project_blobs WHERE project_id = ? AND sha256 IN (${part.map(() => '?').join(',')})`)
      .bind(projectId, ...part).run();
  }
  return { versions: drop.length, blobs: orphans.length };
}

async function maybePrune(env: Bindings, projectId: string) {
  const row = await env.DB.prepare('SELECT COUNT(*) AS n FROM project_versions WHERE project_id = ?').bind(projectId).first<{ n: number }>();
  if ((row?.n ?? 0) > RETENTION.recent + RETENTION.days + RETENTION.slack) await pruneProject(env, projectId);
}

const room = (env: Bindings, projectId: string) => env.ROOMS.get(env.ROOMS.idFromName(projectId));

async function tellRoom(env: Bindings, projectId: string, path: string, body?: unknown) {
  try {
    await room(env, projectId).fetch(`https://room${path}`, { method: 'POST', body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {}
}

function later(c: Ctx, work: Promise<unknown>) {
  const p = work.catch(() => {});
  try {
    c.executionCtx.waitUntil(p);
    return Promise.resolve();
  } catch {
    return p;
  }
}

export const projects = new Hono<AppEnv>();

projects.use('*', requireUser);

projects.get('/', async (c) => {
  const rows = await c.env.DB.prepare(
    `SELECT p.*, m.role AS role, m.seen_at AS seen_at, u.name AS owner_name FROM project_members m
     JOIN projects p ON p.id = m.project_id JOIN users u ON u.id = p.owner_id
     WHERE m.user_id = ? ORDER BY p.updated_at DESC LIMIT 500`,
  ).bind(c.get('user').id).all<ProjectRow & { role: Role; owner_name: string; seen_at: number }>();
  return c.json({
    projects: rows.results.map((r) => ({
      ...describeProject(r, r.role),
      owner: r.owner_name,
      // Anything on the project that happened after this member last looked at it.
      unread: r.updated_at > r.seen_at,
    })),
  });
});

projects.post('/', async (c) => {
  const body = await c.req.json<{ name?: unknown; kind?: unknown }>().catch(() => null);
  const name = cleanName(body?.name);
  const kind = typeof body?.kind === 'string' && /^[a-z]{1,20}$/.test(body.kind) ? body.kind : 'docs';
  if (!name) return c.json({ error: 'invalid_name' }, 400);
  const id = crypto.randomUUID();
  const now = Date.now();
  const user = c.get('user');
  await c.env.DB.batch([
    c.env.DB.prepare('INSERT INTO projects (id, owner_id, name, kind, head, created_at, updated_at) VALUES (?, ?, ?, ?, NULL, ?, ?)')
      .bind(id, user.id, name, kind, now, now),
    c.env.DB.prepare('INSERT INTO project_members (project_id, user_id, role, added_at) VALUES (?, ?, ?, ?)')
      .bind(id, user.id, 'owner', now),
  ]);
  return c.json(describeProject({ id, owner_id: user.id, name, kind, head: null, created_at: now, updated_at: now }, 'owner'), 201);
});

projects.get('/:id', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  return c.json(describeProject(a.project, a.role));
});

projects.patch('/:id', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ name?: unknown }>().catch(() => null);
  const name = cleanName(body?.name);
  if (!name) return c.json({ error: 'invalid_name' }, 400);
  const now = Date.now();
  await c.env.DB.prepare('UPDATE projects SET name = ?, updated_at = ? WHERE id = ?').bind(name, now, a.project.id).run();
  return c.json(describeProject({ ...a.project, name, updated_at: now }, a.role));
});

projects.delete('/:id', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  await deleteProjectData(c.env, a.project.id);
  return c.body(null, 204);
});

async function gunzip(bytes: ArrayBuffer, limit: number): Promise<ArrayBuffer | null> {
  try {
    const reader = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip')).getReader();
    const parts: Uint8Array[] = [];
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > limit) {
        await reader.cancel();
        return null;
      }
      parts.push(value);
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const p of parts) {
      out.set(p, at);
      at += p.byteLength;
    }
    return out.buffer;
  } catch {
    return null;
  }
}

projects.post('/:id/blobs/missing', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ hashes?: unknown }>().catch(() => null);
  const hashes = Array.isArray(body?.hashes) ? [...new Set(body.hashes.filter((h): h is string => typeof h === 'string' && HASH.test(h)))] : null;
  if (!hashes || hashes.length > MAX_QUERY_HASHES) return c.json({ error: 'invalid_hashes' }, 400);
  if (!hashes.length) return c.json({ missing: [] });
  const known = new Set<string>();
  for (let i = 0; i < hashes.length; i += 90) {
    const part = hashes.slice(i, i + 90);
    const rows = await c.env.DB.prepare(`SELECT sha256 FROM project_blobs WHERE project_id = ? AND sha256 IN (${part.map(() => '?').join(',')})`)
      .bind(a.project.id, ...part).all<{ sha256: string }>();
    for (const r of rows.results) known.add(r.sha256);
  }
  return c.json({ missing: hashes.filter((h) => !known.has(h)) });
});

projects.put('/:id/blobs/:hash', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const hash = c.req.param('hash');
  if (!HASH.test(hash)) return c.json({ error: 'invalid_hash' }, 400);
  const length = Number(c.req.header('content-length'));
  if (Number.isFinite(length) && length > maxUpload(c.env)) return c.json({ error: 'too_large' }, 413);
  const bytes = await c.req.arrayBuffer();
  if (bytes.byteLength > maxUpload(c.env)) return c.json({ error: 'too_large' }, 413);
  const encoding = c.req.header('x-blob-encoding');
  if (encoding && encoding !== GZIP) return c.json({ error: 'invalid_encoding' }, 400);
  const raw = encoding === GZIP ? await gunzip(bytes, maxUpload(c.env)) : bytes;
  if (!raw) return c.json({ error: 'invalid_body' }, 400);
  if ((await sha256HexBytes(raw)) !== hash) return c.json({ error: 'hash_mismatch' }, 400);
  await c.env.BUCKET.put(blobKey(a.project.id, hash), bytes, {
    httpMetadata: { contentType: 'application/octet-stream' },
    customMetadata: encoding === GZIP ? { encoding: GZIP } : {},
  });
  await c.env.DB.prepare('INSERT INTO project_blobs (project_id, sha256, size, created_at) VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING')
    .bind(a.project.id, hash, raw.byteLength, Date.now()).run();
  return c.json({ hash, size: raw.byteLength, stored: bytes.byteLength }, 201);
});

projects.get('/:id/blobs/:hash', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const hash = c.req.param('hash');
  if (!HASH.test(hash)) return c.json({ error: 'invalid_hash' }, 400);
  const obj = await c.env.BUCKET.get(blobKey(a.project.id, hash));
  if (!obj) return c.json({ error: 'not_found' }, 404);
  const headers: Record<string, string> = {
    'content-type': 'application/octet-stream',
    'content-length': String(obj.size),
    'cache-control': 'private, max-age=31536000, immutable',
  };
  if (obj.customMetadata?.encoding === GZIP) headers['x-blob-encoding'] = GZIP;
  return new Response(obj.body, { headers });
});

projects.get('/:id/live', async (c) => {
  if (c.req.header('upgrade')?.toLowerCase() !== 'websocket') return c.json({ error: 'expected_websocket' }, 426);
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const user = c.get('user');
  const peer = { id: user.id, name: user.name, avatarUrl: user.avatarUrl, device: (c.req.query('device') ?? '').slice(0, 80), file: null, since: 0 };
  const res = await room(c.env, a.project.id).fetch('https://room/connect', {
    headers: { upgrade: 'websocket', 'x-room-peer': JSON.stringify(peer) },
  });
  if (!res.webSocket) return res;
  return new Response(null, { status: 101, webSocket: res.webSocket });
});

projects.get('/:id/head', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const head = a.project.head ? await readVersion(c.env, a.project.id, a.project.head, true) : null;
  return c.json({ project: describeProject(a.project, a.role), head });
});

projects.get('/:id/limits', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  return c.json(await limitsFor(c.env, a.project.owner_id));
});

projects.get('/:id/versions', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const limit = Math.min(Math.max(Number(c.req.query('limit')) || 50, 1), 200);
  const rows = await c.env.DB.prepare(
    'SELECT v.*, u.name AS author_name FROM project_versions v LEFT JOIN users u ON u.id = v.author_id WHERE v.project_id = ? ORDER BY v.created_at DESC LIMIT ?',
  ).bind(a.project.id, limit).all<VersionRow>();
  return c.json({ versions: rows.results.map((r) => describeVersion(r, false)) });
});

projects.get('/:id/versions/:vid', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const v = await readVersion(c.env, a.project.id, c.req.param('vid'), true);
  return v ? c.json(v) : c.json({ error: 'not_found' }, 404);
});

projects.post('/:id/versions', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ parent?: unknown; message?: unknown; meta?: unknown; files?: unknown }>().catch(() => null);
  const parent = body?.parent === null || body?.parent === undefined ? null : typeof body.parent === 'string' ? body.parent : undefined;
  const files = body?.files;
  if (parent === undefined || !files || typeof files !== 'object' || Array.isArray(files)) return c.json({ error: 'invalid_version' }, 400);
  const entries = Object.entries(files as Record<string, unknown>);
  if (entries.length > MAX_FILES) return c.json({ error: 'too_many_files' }, 413);
  if (!entries.every(([p, h]) => validPath(p) && typeof h === 'string' && HASH.test(h))) return c.json({ error: 'invalid_files' }, 400);
  const filesJson = JSON.stringify(Object.fromEntries(entries.sort(([x], [y]) => (x < y ? -1 : x > y ? 1 : 0))));
  if (filesJson.length > MAX_FILES_JSON) return c.json({ error: 'too_large' }, 413);
  const meta = body?.meta && typeof body.meta === 'object' && !Array.isArray(body.meta) ? body.meta : {};
  const metaJson = JSON.stringify(meta);
  if (metaJson.length > MAX_META_JSON) return c.json({ error: 'too_large' }, 413);
  const message = typeof body?.message === 'string' ? body.message.slice(0, 500) : '';

  if (parent !== a.project.head) return c.json({ error: 'conflict', head: a.project.head }, 409);
  const needed = [...new Set(entries.map(([, h]) => h as string))];
  const sizes = new Map<string, number>();
  for (let i = 0; i < needed.length; i += 90) {
    const part = needed.slice(i, i + 90);
    const rows = await c.env.DB.prepare(`SELECT sha256, size FROM project_blobs WHERE project_id = ? AND sha256 IN (${part.map(() => '?').join(',')})`)
      .bind(a.project.id, ...part).all<{ sha256: string; size: number }>();
    for (const r of rows.results) sizes.set(r.sha256, r.size);
  }
  if (sizes.size !== needed.length) return c.json({ error: 'missing_blobs' }, 400);
  const total = entries.reduce((n, [, h]) => n + (sizes.get(h as string) ?? 0), 0);
  const { projectBytes } = await limitsFor(c.env, a.project.owner_id);
  if (total > projectBytes) return c.json({ error: 'project_too_large', limit: projectBytes, size: total }, 413);

  const now = Date.now();
  const id = `${String(now).padStart(13, '0')}-${randomToken(6)}`;
  const user = c.get('user');
  const name = typeof (meta as { name?: unknown }).name === 'string' ? cleanName((meta as { name: string }).name) : '';
  const [, moved] = await c.env.DB.batch([
    c.env.DB.prepare(
      'INSERT INTO project_versions (id, project_id, parent, author_id, message, meta, files, file_count, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
    ).bind(id, a.project.id, parent, user.id, message, metaJson, filesJson, entries.length, now),
    c.env.DB.prepare(
      "UPDATE projects SET head = ?, updated_at = ?, name = CASE WHEN ? = '' THEN name ELSE ? END WHERE id = ? AND head IS ?",
    ).bind(id, now, name, name, a.project.id, parent),
  ]);
  if (!moved.meta.changes) {
    await c.env.DB.prepare('DELETE FROM project_versions WHERE id = ?').bind(id).run();
    const fresh = await c.env.DB.prepare('SELECT head FROM projects WHERE id = ?').bind(a.project.id).first<{ head: string | null }>();
    return c.json({ error: 'conflict', head: fresh?.head ?? null }, 409);
  }
  const prev = parent ? await c.env.DB.prepare('SELECT meta, files FROM project_versions WHERE project_id = ? AND id = ?').bind(a.project.id, parent).first<{ meta: string; files: string }>() : null;
  await recordEvents(c.env, a.project.id, { id: user.id, name: user.name },
    versionEvents(prev ? { meta: JSON.parse(prev.meta), files: JSON.parse(prev.files) } : null, meta as Record<string, unknown>, JSON.parse(filesJson)), id, now);
  await later(c, tellRoom(c.env, a.project.id, '/notify', { type: 'head', head: id, author: { id: user.id, name: user.name } }));
  await later(c, maybePrune(c.env, a.project.id));
  return c.json(await readVersion(c.env, a.project.id, id, false), 201);
});

const memberOf = (env: Bindings, projectId: string, uid: string) => env.DB.prepare(
  'SELECT u.name, m.role FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = ? AND m.user_id = ?',
).bind(projectId, uid).first<{ name: string; role: Role }>();

projects.get('/:id/events', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const before = Number(c.req.query('before') ?? 0) || undefined;
  const limit = Math.min(Math.max(Number(c.req.query('limit') ?? 50) || 50, 1), 200);
  const kind = (c.req.query('kind') ?? '').replace(/[^a-z.]/g, '') || undefined;
  const actor = c.req.query('actor') || undefined;
  return c.json(await listEvents(c.env, a.project.id, { before, limit, kind, actor }));
});

projects.get('/:id/members', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const rows = await c.env.DB.prepare(
    'SELECT u.id, u.name, u.email, u.avatar_url, m.role, m.added_at FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = ? ORDER BY m.added_at',
  ).bind(a.project.id).all<{ id: string; name: string; email: string | null; avatar_url: string | null; role: Role; added_at: number }>();
  const owner = a.role === 'owner';
  return c.json({
    role: a.role,
    // Only the owner needs addresses, and only to manage the team.
    members: rows.results.map((r) => ({ id: r.id, name: r.name, email: owner || r.id === c.get('user').id ? r.email : null, avatarUrl: r.avatar_url, role: r.role, addedAt: r.added_at })),
  });
});

projects.patch('/:id/members/:uid', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ role?: unknown }>().catch(() => null);
  const role = body?.role as Role;
  if (!INVITE_ROLES.includes(role)) return c.json({ error: 'invalid_role' }, 400);
  const uid = c.req.param('uid');
  if (uid === a.project.owner_id) return c.json({ error: 'owner_role_fixed' }, 400);
  const before = await memberOf(c.env, a.project.id, uid);
  const r = await c.env.DB.prepare('UPDATE project_members SET role = ? WHERE project_id = ? AND user_id = ?').bind(role, a.project.id, uid).run();
  if (!r.meta.changes) return c.json({ error: 'not_found' }, 404);
  if (before && before.role !== role) await recordEvents(c.env, a.project.id, c.get('user'), [{ kind: 'member.role', target: uid, title: before.name, detail: { from: before.role, to: role } }]);
  return c.json({ id: uid, role });
});

projects.delete('/:id/members/:uid', async (c) => {
  const uid = c.req.param('uid');
  const self = uid === c.get('user').id;
  const a = await access(c, self ? 'viewer' : 'owner');
  if (a instanceof Response) return a;
  if (uid === a.project.owner_id) return c.json({ error: 'owner_cannot_leave' }, 400);
  const gone = await memberOf(c.env, a.project.id, uid);
  await c.env.DB.prepare('DELETE FROM project_members WHERE project_id = ? AND user_id = ?').bind(a.project.id, uid).run();
  if (gone) await recordEvents(c.env, a.project.id, c.get('user'), [{ kind: self ? 'member.leave' : 'member.remove', target: uid, title: gone.name, detail: { role: gone.role } }]);
  await later(c, tellRoom(c.env, a.project.id, `/kick?user=${encodeURIComponent(uid)}`));
  return c.body(null, 204);
});

projects.post('/:id/invites', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ role?: unknown }>().catch(() => null);
  const role = (body?.role ?? 'editor') as Role;
  if (!INVITE_ROLES.includes(role)) return c.json({ error: 'invalid_role' }, 400);
  const token = INVITE_PREFIX + randomToken(24);
  const now = Date.now();
  const expiresAt = now + INVITE_DAYS * 86_400_000;
  const id = await sha256Hex(token);
  await c.env.DB.prepare('INSERT INTO project_invites (id, project_id, role, created_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)')
    .bind(id, a.project.id, role, c.get('user').id, now, expiresAt).run();
  await recordEvents(c.env, a.project.id, c.get('user'), [{ kind: 'invite.create', detail: { role, expiresAt } }], null, now);
  return c.json({ id, token, role, expiresAt }, 201);
});

projects.get('/:id/invitee', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const email = cleanEmail(c.req.query('email'));
  if (!EMAIL.test(email)) return c.json({ error: 'invalid_email' }, 400);
  const u = await c.env.DB.prepare('SELECT id, name, avatar_url FROM users WHERE lower(email) = ? LIMIT 1')
    .bind(email).first<{ id: string; name: string; avatar_url: string | null }>();
  const member = u ? await c.env.DB.prepare('SELECT role FROM project_members WHERE project_id = ? AND user_id = ?').bind(a.project.id, u.id).first<{ role: Role }>() : null;
  const pending = await c.env.DB.prepare('SELECT 1 AS x FROM project_invites WHERE project_id = ? AND email = ? AND accepted_at IS NULL AND expires_at > ? LIMIT 1')
    .bind(a.project.id, email, Date.now()).first();
  return c.json({
    email,
    user: u ? { id: u.id, name: u.name, avatarUrl: u.avatar_url } : null,
    role: member?.role ?? null,
    pending: !!pending,
  });
});

projects.post('/:id/invites/email', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ email?: unknown; role?: unknown }>().catch(() => null);
  const email = cleanEmail(body?.email);
  const role = (body?.role ?? 'editor') as Role;
  if (!EMAIL.test(email)) return c.json({ error: 'invalid_email' }, 400);
  if (!INVITE_ROLES.includes(role)) return c.json({ error: 'invalid_role' }, 400);
  const me = c.get('user');
  const u = await c.env.DB.prepare('SELECT id, name FROM users WHERE lower(email) = ? LIMIT 1').bind(email).first<{ id: string; name: string }>();
  if (u && (await memberOf(c.env, a.project.id, u.id))) return c.json({ error: 'already_member' }, 409);
  const token = INVITE_PREFIX + randomToken(24);
  const now = Date.now();
  const expiresAt = now + INVITE_DAYS * 86_400_000;
  const id = await sha256Hex(token);
  await c.env.DB.batch([
    c.env.DB.prepare('DELETE FROM project_invites WHERE project_id = ? AND email = ? AND accepted_at IS NULL').bind(a.project.id, email),
    c.env.DB.prepare('INSERT INTO project_invites (id, project_id, role, created_by, created_at, expires_at, email) VALUES (?, ?, ?, ?, ?, ?, ?)')
      .bind(id, a.project.id, role, me.id, now, expiresAt, email),
  ]);
  await recordEvents(c.env, a.project.id, me, [{ kind: 'invite.create', target: u?.id, title: u?.name ?? email, detail: { role, expiresAt, email } }], null, now);
  const mailed = await sendInviteMail(c.env, email, {
    token, role, project: a.project.name, inviter: me.name, invitee: u?.name ?? null, expiresAt,
  }).catch(() => false);
  return c.json({ id, email, role, expiresAt, mailed }, 201);
});

projects.get('/:id/invites', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const now = Date.now();
  const rows = await c.env.DB.prepare(
    'SELECT i.id, i.role, i.created_at, i.expires_at, i.uses, i.email, i.accepted_at, u.name AS created_by, v.name AS invitee_name, v.avatar_url AS invitee_avatar FROM project_invites i LEFT JOIN users u ON u.id = i.created_by LEFT JOIN users v ON i.email IS NOT NULL AND lower(v.email) = i.email WHERE i.project_id = ? ORDER BY i.created_at DESC LIMIT 100',
  ).bind(a.project.id).all<{ id: string; role: Role; created_at: number; expires_at: number; uses: number; email: string | null; accepted_at: number | null; created_by: string | null; invitee_name: string | null; invitee_avatar: string | null }>();
  return c.json({
    invites: rows.results.map((r) => ({
      id: r.id,
      role: r.role,
      uses: r.uses,
      createdBy: r.created_by ?? '',
      createdAt: r.created_at,
      expiresAt: r.expires_at,
      expired: r.expires_at <= now,
      email: r.email,
      acceptedAt: r.accepted_at,
      inviteeName: r.invitee_name,
      inviteeAvatar: r.invitee_avatar,
    })),
  });
});

projects.delete('/:id/invites/:iid', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  await c.env.DB.prepare('DELETE FROM project_invites WHERE project_id = ? AND id = ?')
    .bind(a.project.id, c.req.param('iid')).run();
  return c.body(null, 204);
});

// Marks everything up to now as read, so the cloud list can show what is new.
projects.post('/:id/seen', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const now = Date.now();
  await c.env.DB.prepare('UPDATE project_members SET seen_at = ? WHERE project_id = ? AND user_id = ?')
    .bind(now, a.project.id, c.get('user').id).run();
  return c.json({ seenAt: now });
});

type CommentRow = { id: string; author_id: string; author_name: string | null; parent_id: string | null; path: string; line: number; quote: string; body: string; resolved: number; created_at: number; updated_at: number };
type ReactionRow = { comment_id: string; emoji: string; user_id: string; user_name: string | null };
type ReactionSummary = { emoji: string; count: number; mine: boolean; users: { id: string; name: string }[] };

const REACTIONS = ['👍', '❤️', '😄', '🎉', '👀', '✅', '🙏', '🔥'];

function reactionsOf(rows: ReactionRow[], me: string) {
  const by = new Map<string, Map<string, { count: number; mine: boolean; users: Map<string, string> }>>();
  for (const r of rows) {
    const per = by.get(r.comment_id) ?? new Map();
    const cur = per.get(r.emoji) ?? { count: 0, mine: false, users: new Map<string, string>() };
    cur.count += 1;
    cur.mine = cur.mine || r.user_id === me;
    if (!cur.users.has(r.user_id)) cur.users.set(r.user_id, r.user_name ?? '');
    per.set(r.emoji, cur);
    by.set(r.comment_id, per);
  }
  return (id: string): ReactionSummary[] => [...(by.get(id) ?? new Map()).entries()]
    .sort((a, b) => REACTIONS.indexOf(a[0]) - REACTIONS.indexOf(b[0]))
    .map(([emoji, v]) => ({
      emoji,
      count: v.count,
      mine: v.mine,
      users: [...v.users.entries()].map(([id, name]) => ({ id, name })),
    }));
}

const describeComment = (r: CommentRow, reactions: ReactionSummary[] = []) => ({
  id: r.id,
  author: { id: r.author_id, name: r.author_name ?? '' },
  parentId: r.parent_id,
  path: r.path,
  line: r.line,
  quote: r.quote,
  body: r.body,
  mentions: parseMentions(r.body),
  reactions,
  resolved: r.resolved === 1,
  createdAt: r.created_at,
  updatedAt: r.updated_at,
});

const MAX_BODY = 4000;
const MAX_QUOTE = 400;
const MAX_LINE = 10_000_000;
const EXCERPT = 280;

const cleanBody = (v: unknown) => (typeof v === 'string' ? v.trim().slice(0, MAX_BODY) : '');

async function readComment(env: Bindings, projectId: string, cid: string) {
  const row = await env.DB.prepare(
    'SELECT c.*, u.name AS author_name FROM project_comments c LEFT JOIN users u ON u.id = c.author_id WHERE c.project_id = ? AND c.id = ?',
  ).bind(projectId, cid).first<CommentRow>();
  return row;
}

async function reactionsFor(env: Bindings, ids: string[], me: string) {
  if (ids.length === 0) return reactionsOf([], me);
  const rows = await env.DB.prepare(
    `SELECT r.comment_id, r.emoji, r.user_id, u.name AS user_name FROM comment_reactions r LEFT JOIN users u ON u.id = r.user_id WHERE r.comment_id IN (${ids.map(() => '?').join(',')}) ORDER BY r.created_at`,
  ).bind(...ids).all<ReactionRow>();
  return reactionsOf(rows.results, me);
}

async function projectReactions(env: Bindings, projectId: string, me: string) {
  const rows = await env.DB.prepare(
    'SELECT r.comment_id, r.emoji, r.user_id, u.name AS user_name FROM comment_reactions r JOIN project_comments c ON c.id = r.comment_id LEFT JOIN users u ON u.id = r.user_id WHERE c.project_id = ? ORDER BY r.created_at',
  ).bind(projectId).all<ReactionRow>();
  return reactionsOf(rows.results, me);
}

async function commentNotices(env: Bindings, project: ProjectRow, comment: CommentRow, actor: { id: string; name: string }, previous = '') {
  const members = await env.DB.prepare('SELECT user_id FROM project_members WHERE project_id = ?')
    .bind(project.id).all<{ user_id: string }>();
  const inProject = new Set(members.results.map((m) => m.user_id));
  const before = new Set(parseMentions(previous).filter((m) => m.kind === 'user').map((m) => m.id));
  const excerpt = plainBody(comment.body).slice(0, EXCERPT);
  const root = comment.parent_id ? await readComment(env, project.id, comment.parent_id) : null;
  const mail = { line: comment.line, quote: (root ?? comment).quote, full: plainBody(comment.body).slice(0, 2000), thread: root ? plainBody(root.body).slice(0, 400) : '' };
  const base = { projectId: project.id, projectName: project.name, commentId: comment.parent_id ?? comment.id, actor, path: comment.path, excerpt, mail };
  const notices: Notice[] = [];
  const told = new Set<string>([actor.id]);
  for (const m of parseMentions(comment.body)) {
    if (m.kind !== 'user' || told.has(m.id) || before.has(m.id) || !inProject.has(m.id)) continue;
    told.add(m.id);
    notices.push({ ...base, userId: m.id, kind: 'mention' });
  }
  if (previous) return notices;
  if (comment.parent_id) {
    const thread = await env.DB.prepare(
      'SELECT DISTINCT author_id FROM project_comments WHERE project_id = ? AND (id = ? OR parent_id = ?)',
    ).bind(project.id, comment.parent_id, comment.parent_id).all<{ author_id: string }>();
    for (const t of thread.results) {
      if (told.has(t.author_id) || !inProject.has(t.author_id)) continue;
      told.add(t.author_id);
      notices.push({ ...base, userId: t.author_id, kind: 'reply' });
    }
  } else if (!told.has(project.owner_id) && inProject.has(project.owner_id)) {
    notices.push({ ...base, userId: project.owner_id, kind: 'comment' });
  }
  return notices;
}

projects.get('/:id/comments', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const path = c.req.query('path');
  if (path !== undefined && !validPath(path)) return c.json({ error: 'invalid_path' }, 400);
  const limit = Math.min(Math.max(Number(c.req.query('limit')) || 200, 1), 500);
  const rows = path
    ? await c.env.DB.prepare(
        'SELECT c.*, u.name AS author_name FROM project_comments c LEFT JOIN users u ON u.id = c.author_id WHERE c.project_id = ? AND c.path = ? ORDER BY c.line, c.created_at LIMIT ?',
      ).bind(a.project.id, path, limit).all<CommentRow>()
    : await c.env.DB.prepare(
        'SELECT c.*, u.name AS author_name FROM project_comments c LEFT JOIN users u ON u.id = c.author_id WHERE c.project_id = ? ORDER BY c.created_at DESC LIMIT ?',
      ).bind(a.project.id, limit).all<CommentRow>();
  const reactions = await projectReactions(c.env, a.project.id, c.get('user').id);
  return c.json({ comments: rows.results.map((r) => describeComment(r, reactions(r.id))) });
});

projects.post('/:id/comments', async (c) => {
  const a = await access(c, 'commenter');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ path?: unknown; line?: unknown; quote?: unknown; body?: unknown; parentId?: unknown }>().catch(() => null);
  const text = cleanBody(body?.body);
  let path = typeof body?.path === 'string' ? body.path : '';
  let line = Number(body?.line);
  // The selected text the comment hangs on, so it still makes sense if lines move.
  let quote = typeof body?.quote === 'string' ? body.quote.trim().slice(0, MAX_QUOTE) : '';
  let parentId: string | null = null;
  if (typeof body?.parentId === 'string' && body.parentId) {
    const parent = await readComment(c.env, a.project.id, body.parentId);
    if (!parent) return c.json({ error: 'not_found' }, 404);
    parentId = parent.parent_id ?? parent.id;
    ({ path, line } = parent);
    quote = '';
  }
  if (!validPath(path) || !Number.isInteger(line) || line < 1 || line > MAX_LINE || !text) {
    return c.json({ error: 'invalid_comment' }, 400);
  }
  const id = crypto.randomUUID();
  const now = Date.now();
  const author = c.get('user');
  const statements = [
    c.env.DB.prepare(
      'INSERT INTO project_comments (id, project_id, author_id, parent_id, path, line, quote, body, resolved, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)',
    ).bind(id, a.project.id, author.id, parentId, path, line, quote, text, now, now),
    // A comment is activity too, so it lights the "new" dot in other members' lists.
    c.env.DB.prepare('UPDATE projects SET updated_at = ? WHERE id = ?').bind(now, a.project.id),
  ];
  if (parentId) statements.push(c.env.DB.prepare('UPDATE project_comments SET resolved = 0 WHERE project_id = ? AND id = ?').bind(a.project.id, parentId));
  await c.env.DB.batch(statements);
  const row: CommentRow = { id, author_id: author.id, author_name: author.name, parent_id: parentId, path, line, quote, body: text, resolved: 0, created_at: now, updated_at: now };
  const actor = { id: author.id, name: author.name };
  await later(c, commentNotices(c.env, a.project, row, actor).then((n) => deliver(c.env, n)));
  await later(c, tellRoom(c.env, a.project.id, '/notify', { type: 'comment', id, author: actor }));
  return c.json(describeComment(row), 201);
});

projects.post('/:id/comments/:cid/reactions', async (c) => {
  const a = await access(c, 'commenter');
  if (a instanceof Response) return a;
  const row = await readComment(c.env, a.project.id, c.req.param('cid'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  const body = await c.req.json<{ emoji?: unknown }>().catch(() => null);
  const emoji = typeof body?.emoji === 'string' ? body.emoji : '';
  if (!REACTIONS.includes(emoji)) return c.json({ error: 'invalid_reaction' }, 400);
  const me = c.get('user');
  const had = await c.env.DB.prepare('DELETE FROM comment_reactions WHERE comment_id = ? AND user_id = ? AND emoji = ?')
    .bind(row.id, me.id, emoji).run();
  if (!had.meta.changes) {
    await c.env.DB.prepare('INSERT INTO comment_reactions (comment_id, user_id, emoji, created_at) VALUES (?, ?, ?, ?)')
      .bind(row.id, me.id, emoji, Date.now()).run();
    if (row.author_id !== me.id) {
      await later(c, deliver(c.env, [{
        userId: row.author_id, projectId: a.project.id, projectName: a.project.name, commentId: row.parent_id ?? row.id,
        actor: { id: me.id, name: me.name }, kind: 'reaction', path: row.path, excerpt: `${emoji} ${plainBody(row.body).slice(0, EXCERPT)}`,
      }]));
    }
  }
  await later(c, tellRoom(c.env, a.project.id, '/notify', { type: 'comment', id: row.id, author: { id: row.author_id, name: row.author_name ?? '' } }));
  const reactions = await reactionsFor(c.env, [row.id], me.id);
  return c.json(describeComment(row, reactions(row.id)));
});

projects.patch('/:id/comments/:cid', async (c) => {
  const a = await access(c, 'commenter');
  if (a instanceof Response) return a;
  const row = await readComment(c.env, a.project.id, c.req.param('cid'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  const body = await c.req.json<{ body?: unknown; resolved?: unknown }>().catch(() => null);
  const mine = row.author_id === c.get('user').id;
  const text = body?.body === undefined ? null : cleanBody(body.body);
  if (text !== null && !text) return c.json({ error: 'invalid_comment' }, 400);
  if (text !== null && !mine) return c.json({ error: 'forbidden' }, 403);
  const resolved = body?.resolved === undefined ? null : body.resolved === true ? 1 : 0;
  if (text === null && resolved === null) return c.json({ error: 'invalid_comment' }, 400);
  const now = Date.now();
  await c.env.DB.prepare('UPDATE project_comments SET body = ?, resolved = ?, updated_at = ? WHERE project_id = ? AND id = ?')
    .bind(text ?? row.body, resolved ?? row.resolved, now, a.project.id, row.id).run();
  const next = { ...row, body: text ?? row.body, resolved: resolved ?? row.resolved, updated_at: now };
  if (text !== null) {
    const actor = { id: c.get('user').id, name: c.get('user').name };
    await later(c, commentNotices(c.env, a.project, next, actor, row.body).then((n) => deliver(c.env, n)));
  }
  await later(c, tellRoom(c.env, a.project.id, '/notify', { type: 'comment', id: row.id, author: { id: row.author_id, name: row.author_name ?? '' } }));
  const reactions = await reactionsFor(c.env, [row.id], c.get('user').id);
  return c.json(describeComment(next, reactions(row.id)));
});

projects.delete('/:id/comments/:cid', async (c) => {
  const a = await access(c, 'commenter');
  if (a instanceof Response) return a;
  const row = await readComment(c.env, a.project.id, c.req.param('cid'));
  if (!row) return c.json({ error: 'not_found' }, 404);
  if (row.author_id !== c.get('user').id && a.role !== 'owner') return c.json({ error: 'forbidden' }, 403);
  await c.env.DB.prepare('DELETE FROM project_comments WHERE project_id = ? AND (id = ? OR parent_id = ?)').bind(a.project.id, row.id, row.id).run();
  await later(c, tellRoom(c.env, a.project.id, '/notify', { type: 'comment', id: row.id, deleted: true }));
  return c.body(null, 204);
});

projects.get('/:id/share', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const s = await readShare(c.env, a.project.id);
  return c.json(RANK[a.role] >= RANK.editor ? describeShare(c.env, s) : { ...describeShare(c.env, s), build: null });
});

projects.post('/:id/share', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  const now = Date.now();
  await c.env.DB.prepare('INSERT INTO project_shares (project_id, token, created_by, created_at) VALUES (?, ?, ?, ?) ON CONFLICT (project_id) DO NOTHING')
    .bind(a.project.id, `${SHARE_PREFIX}${randomToken(18)}`, c.get('user').id, now).run();
  const s = await readShare(c.env, a.project.id);
  await recordEvents(c.env, a.project.id, c.get('user'), [{ kind: 'link.enable' }], null, now);
  return c.json(describeShare(c.env, s), 201);
});

projects.delete('/:id/share', async (c) => {
  const a = await access(c, 'owner');
  if (a instanceof Response) return a;
  await c.env.DB.prepare('DELETE FROM project_shares WHERE project_id = ?').bind(a.project.id).run();
  await recordEvents(c.env, a.project.id, c.get('user'), [{ kind: 'link.disable' }]);
  return c.json(describeShare(c.env, null));
});

async function storeBuild(env: Bindings, projectId: string, userId: string, kind: string, body: ArrayBuffer) {
  const hash = await sha256HexBytes(body);
  const before = await readBuild(env, projectId);
  if (before?.hash === hash && before.kind === kind) return;
  await env.BUCKET.put(buildKey(projectId), body, { httpMetadata: { contentType: BUILD_TYPES[kind] }, customMetadata: { kind, hash } });
  await env.DB.prepare(
    'INSERT INTO project_builds (project_id, kind, hash, size, built_at, built_by) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (project_id) DO UPDATE SET kind = excluded.kind, hash = excluded.hash, size = excluded.size, built_at = excluded.built_at, built_by = excluded.built_by',
  ).bind(projectId, kind, hash, body.byteLength, Date.now(), userId).run();
}

async function putBuild(c: Ctx) {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const kind = c.req.query('kind') ?? '';
  if (!BUILD_TYPES[kind]) return c.json({ error: 'invalid_kind' }, 400);
  const body = await c.req.arrayBuffer();
  if (!body.byteLength) return c.json({ error: 'empty' }, 400);
  if (body.byteLength > maxUpload(c.env)) return c.json({ error: 'too_large', limit: maxUpload(c.env) }, 413);
  await storeBuild(c.env, a.project.id, c.get('user').id, kind, body);
  return c.json({ ...describeShare(c.env, await readShare(c.env, a.project.id)), current: describeBuild(await readBuild(c.env, a.project.id)) });
}

projects.put('/:id/build', putBuild);

projects.post('/:id/compile', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  if (!c.env.RUNTIME) return c.json({ error: 'build_unavailable' }, 503);
  if (!a.project.head) return c.json({ error: 'empty' }, 400);
  const head = await readVersion(c.env, a.project.id, a.project.head, true);
  const { files } = await headPayload(c.env, a.project.id, (head?.files ?? {}) as Record<string, string>, BUILD_LIMITS);
  const meta = (head?.meta ?? {}) as Record<string, unknown>;
  const main = typeof meta.main === 'string' && meta.main ? meta.main : 'main.tex';
  const res = await c.env.RUNTIME.fetch(`https://runtime/build/${a.project.id}`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ files, main }),
  });
  if (res.status === 409) return c.json({ error: 'busy' }, 409);
  if (res.status === 503) return c.json({ error: 'capacity' }, 503);
  const out = await res.json<{ ok: boolean; errors: string[]; log: string; pdf: string | null }>().catch(() => null);
  if (!out) return c.json({ error: 'build_failed' }, 502);
  if (out.ok && out.pdf) await storeBuild(c.env, a.project.id, c.get("user").id, "pdf", fromBase64(out.pdf).buffer);
  return c.json({ ok: out.ok, errors: out.errors, log: out.log, head: a.project.head, current: describeBuild(await readBuild(c.env, a.project.id)) });
});
projects.put('/:id/share/build', putBuild);

projects.get('/:id/build', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  c.header('cache-control', 'no-store');
  return c.json({ build: describeBuild(await readBuild(c.env, a.project.id)) });
});

projects.get('/:id/build/file', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const b = await readBuild(c.env, a.project.id);
  if (!b) return c.json({ error: 'not_found' }, 404);
  const etag = `"${b.hash}"`;
  if (c.req.header('if-none-match') === etag) return new Response(null, { status: 304, headers: { etag } });
  const obj = await c.env.BUCKET.get(buildKey(a.project.id));
  if (!obj) return c.json({ error: 'not_found' }, 404);
  const pdf = b.kind === 'pdf';
  const headers: Record<string, string> = {
    'content-type': BUILD_TYPES[b.kind] ?? 'application/octet-stream',
    'content-length': String(obj.size),
    'cache-control': 'private, no-cache',
    etag,
    'x-content-type-options': 'nosniff',
  };
  if (pdf) headers['content-disposition'] = `inline; filename="${encodeURIComponent(a.project.name || 'document')}.pdf"`;
  else headers['content-security-policy'] = BUILD_SANDBOX;
  return new Response(obj.body, { headers });
});

export const invites = new Hono<AppEnv>();

invites.use('*', requireUser);

invites.post('/preview', async (c) => {
  const body = await c.req.json<{ token?: unknown }>().catch(() => null);
  const token = typeof body?.token === 'string' ? body.token.trim() : '';
  if (!token.startsWith(INVITE_PREFIX)) return c.json({ error: 'invalid_invite' }, 400);
  const r = await c.env.DB.prepare(
    'SELECT i.role, i.expires_at, i.email, i.accepted_at, i.project_id, p.name AS project_name, p.kind AS project_kind, u.name AS inviter_name, u.avatar_url AS inviter_avatar FROM project_invites i JOIN projects p ON p.id = i.project_id LEFT JOIN users u ON u.id = i.created_by WHERE i.id = ?',
  ).bind(await sha256Hex(token)).first<{ role: Role; expires_at: number; email: string | null; accepted_at: number | null; project_id: string; project_name: string; project_kind: string; inviter_name: string | null; inviter_avatar: string | null }>();
  if (!r) return c.json({ error: 'invite_expired' }, 410);
  const user = c.get('user');
  const member = await c.env.DB.prepare('SELECT role FROM project_members WHERE project_id = ? AND user_id = ?').bind(r.project_id, user.id).first<{ role: Role }>();
  return c.json({
    projectId: r.project_id,
    projectName: r.project_name,
    projectKind: r.project_kind,
    role: r.role,
    inviter: { name: r.inviter_name ?? '', avatarUrl: r.inviter_avatar },
    email: r.email,
    expiresAt: r.expires_at,
    expired: r.expires_at <= Date.now() || (!!r.email && !!r.accepted_at && !member),
    member: !!member,
    match: !r.email || (user.email ?? '').trim().toLowerCase() === r.email,
  });
});

invites.post('/accept', async (c) => {
  const body = await c.req.json<{ token?: unknown }>().catch(() => null);
  const token = typeof body?.token === 'string' ? body.token.trim() : '';
  if (!token.startsWith(INVITE_PREFIX)) return c.json({ error: 'invalid_invite' }, 400);
  const invite = await c.env.DB.prepare('SELECT * FROM project_invites WHERE id = ?')
    .bind(await sha256Hex(token)).first<{ id: string; project_id: string; role: Role; expires_at: number; email: string | null; accepted_at: number | null }>();
  if (!invite || invite.expires_at <= Date.now()) return c.json({ error: 'invite_expired' }, 410);
  const user = c.get('user');
  if (invite.email && (user.email ?? '').trim().toLowerCase() !== invite.email) return c.json({ error: 'invite_wrong_account', email: invite.email }, 403);
  const existing = await c.env.DB.prepare('SELECT role FROM project_members WHERE project_id = ? AND user_id = ?')
    .bind(invite.project_id, user.id).first<{ role: Role }>();
  if (invite.email && invite.accepted_at && !existing) return c.json({ error: 'invite_expired' }, 410);
  const now = Date.now();
  if (!existing) {
    await c.env.DB.batch([
      c.env.DB.prepare('INSERT INTO project_members (project_id, user_id, role, added_at) VALUES (?, ?, ?, ?)').bind(invite.project_id, user.id, invite.role, now),
      c.env.DB.prepare('UPDATE project_invites SET uses = uses + 1, accepted_at = COALESCE(accepted_at, ?) WHERE id = ?').bind(now, invite.id),
    ]);
    await recordEvents(c.env, invite.project_id, user, [{ kind: 'member.join', target: user.id, title: user.name, detail: { role: invite.role } }], null, now);
  } else if (RANK[invite.role] > RANK[existing.role]) {
    await c.env.DB.prepare('UPDATE project_members SET role = ? WHERE project_id = ? AND user_id = ?').bind(invite.role, invite.project_id, user.id).run();
    await recordEvents(c.env, invite.project_id, user, [{ kind: 'member.role', target: user.id, title: user.name, detail: { from: existing.role, to: invite.role } }], null, now);
  }
  const project = await c.env.DB.prepare('SELECT * FROM projects WHERE id = ?').bind(invite.project_id).first<ProjectRow>();
  if (!project) return c.json({ error: 'invite_expired' }, 410);
  const role = existing && RANK[existing.role] >= RANK[invite.role] ? existing.role : invite.role;
  return c.json(describeProject(project, role));
});

const AGENT_RUN_PREFIX = 'olm_run_';
const AGENT_RUN_TTL = 3600;
const AGENT_MAX_PROMPT = 40_000;
const CONV_ID = /^[A-Za-z0-9_-]{6,64}$/;
const agentKey = (projectId: string, rest: string) => `projects/${projectId}/agent/${rest}`;
const runKey = (token: string) => `agentrun:${token}`;

type AgentDone = { code: number | null; stderr: string; changed: Record<string, string>; deleted: string[]; session: string | null; sessionLog: string | null };

type AgentConversation = {
  id: string; title: string; purpose: string; llm: string; sessionId: string;
  created: number; updated: number; pinned: boolean; archived: boolean; last: string; learn?: boolean;
};

async function readJson<T>(env: Bindings, key: string, fallback: T): Promise<T> {
  const obj = await env.BUCKET.get(key);
  if (!obj) return fallback;
  try { return JSON.parse(await obj.text()) as T; } catch { return fallback; }
}

const conversations = (env: Bindings, projectId: string) => readJson<AgentConversation[]>(env, agentKey(projectId, 'conversations.json'), []);
const saveConversations = (env: Bindings, projectId: string, list: AgentConversation[]) =>
  env.BUCKET.put(agentKey(projectId, 'conversations.json'), JSON.stringify(list), { httpMetadata: { contentType: 'application/json' } });

async function blobBytes(env: Bindings, projectId: string, hash: string) {
  const obj = await env.BUCKET.get(blobKey(projectId, hash));
  if (!obj) return null;
  if (obj.customMetadata?.encoding !== GZIP) return new Uint8Array(await obj.arrayBuffer());
  return new Uint8Array(await new Response(obj.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
}

const toBase64 = (bytes: Uint8Array) => {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};
const fromBase64 = (b64: string) => Uint8Array.from(atob(b64), (ch) => ch.charCodeAt(0));

type Limits = { file: number; total: number };
const AGENT_LIMITS: Limits = { file: 2 * 1024 * 1024, total: 40 * 1024 * 1024 };
const BUILD_LIMITS: Limits = { file: 20 * 1024 * 1024, total: 60 * 1024 * 1024 };

async function headPayload(env: Bindings, projectId: string, headFiles: Record<string, string>, limits: Limits) {
  const files: Record<string, string> = {};
  const skipped: string[] = [];
  let total = 0;
  for (const [path, hash] of Object.entries(headFiles)) {
    const meta = await env.BUCKET.head(blobKey(projectId, hash));
    if (!meta) continue;
    if (meta.size > limits.file || total + meta.size > limits.total) { skipped.push(path); continue; }
    const bytes = await blobBytes(env, projectId, hash);
    if (!bytes) continue;
    if (bytes.length > limits.file || total + bytes.length > limits.total) { skipped.push(path); continue; }
    total += bytes.length;
    files[path] = toBase64(bytes);
  }
  return { files, skipped };
}

function systemNote(name: string, kind: string, main: string, skipped: string[] = []) {
  return [
    `Bạn là trợ lý viết tài liệu của OfficeLLM, đang làm việc trên dự án "${name}" (loại ${kind}) trên cloud.`,
    main ? `Tệp chính: ${main}.` : '',
    'Thư mục hiện tại là toàn bộ dự án. Đọc và sửa tệp trực tiếp bằng công cụ có sẵn; không có shell và không có mạng.',
    'Khi xong, tóm tắt ngắn gọn những gì đã thay đổi. Trả lời bằng ngôn ngữ người dùng dùng.',
    skipped.length ? `Các tệp sau có trong dự án nhưng quá lớn nên không có trong thư mục; vẫn có thể nhắc tới đường dẫn của chúng: ${skipped.slice(0, 200).join(', ')}.` : '',
  ].filter(Boolean).join('\n');
}

projects.get('/:id/agent/conversations', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  return c.json({ conversations: await conversations(c.env, a.project.id) });
});

projects.post('/:id/agent/conversations', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  const body = await c.req.json<{ purpose?: unknown; title?: unknown; learn?: unknown }>().catch(() => null);
  const now = Date.now();
  const conv: AgentConversation = {
    id: `c_${randomToken(12)}`,
    title: typeof body?.title === 'string' ? body.title.slice(0, 120) : '',
    purpose: typeof body?.purpose === 'string' ? body.purpose.slice(0, 40) : 'chat',
    llm: 'cloud', sessionId: '', created: now, updated: now, pinned: false, archived: false, last: '',
    ...(body?.learn === true ? { learn: true } : {}),
  };
  const list = await conversations(c.env, a.project.id);
  await saveConversations(c.env, a.project.id, [conv, ...list].slice(0, 500));
  return c.json(conv, 201);
});

projects.get('/:id/agent/conversations/:cid/log', async (c) => {
  const a = await access(c, 'viewer');
  if (a instanceof Response) return a;
  const cid = c.req.param('cid');
  if (!CONV_ID.test(cid)) return c.json({ error: 'not_found' }, 404);
  const obj = await c.env.BUCKET.get(agentKey(a.project.id, `${cid}.jsonl`));
  const lines = obj ? (await obj.text()).split('\n').filter(Boolean) : [];
  return c.json({ log: lines.map((l) => { try { return JSON.parse(l); } catch { return null; } }).filter(Boolean) });
});

projects.post('/:id/agent/conversations/:cid/turn', async (c) => {
  const a = await access(c, 'editor');
  if (a instanceof Response) return a;
  if (!c.env.RUNTIME || !c.env.AGENT_API_KEY) return c.json({ error: 'agent_unavailable' }, 503);
  const cid = c.req.param('cid');
  const list = await conversations(c.env, a.project.id);
  const conv = list.find((x) => x.id === cid);
  if (!conv) return c.json({ error: 'not_found' }, 404);
  const body = await c.req.json<{ prompt?: unknown; display?: unknown; model?: unknown }>().catch(() => null);
  const prompt = typeof body?.prompt === 'string' ? body.prompt.slice(0, AGENT_MAX_PROMPT) : '';
  if (!prompt.trim()) return c.json({ error: 'empty_prompt' }, 400);
  const user = c.get('user');
  const projectId = a.project.id;
  const head = a.project.head ? await readVersion(c.env, projectId, a.project.head, true) : null;
  const { files, skipped } = await headPayload(c.env, projectId, (head?.files ?? {}) as Record<string, string>, AGENT_LIMITS);
  const meta = (head?.meta ?? {}) as Record<string, unknown>;
  const session = await readJson<{ id: string; log: string } | null>(c.env, agentKey(projectId, `${cid}.session.json`), null);
  const token = `${AGENT_RUN_PREFIX}${randomToken(24)}`;
  await c.env.KV.put(runKey(token), JSON.stringify({ projectId, userId: user.id }), { expirationTtl: AGENT_RUN_TTL });
  const apiBase = `${(c.env.PUBLIC_URL || new URL(c.req.url).origin).replace(/\/+$/, '')}/v1/agent/anthropic`;
  const upstream = await c.env.RUNTIME.fetch(`https://runtime/turn/${projectId}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      files, prompt, apiBase, apiKey: token,
      session: session?.id ?? null, sessionLog: session?.log ?? null,
      system: systemNote(String(meta.name ?? a.project.name), String(meta.kind ?? a.project.kind), String(meta.main ?? ''), skipped),
      model: typeof body?.model === 'string' && /^[a-z0-9.-]{1,40}$/.test(body.model) ? body.model : c.env.AGENT_MODEL,
    }),
  });
  if (upstream.status === 409) { await c.env.KV.delete(runKey(token)); return c.json({ error: 'busy' }, 409); }
  if (upstream.status === 503) { await c.env.KV.delete(runKey(token)); const e = await upstream.json<{ error?: string }>().catch(() => null); return c.json({ error: e?.error === 'capacity' ? 'capacity' : 'agent_failed' }, 503); }
  if (!upstream.ok || !upstream.body) { await c.env.KV.delete(runKey(token)); return c.json({ error: 'agent_failed' }, 502); }

  const now = Date.now();
  const display = body?.display && typeof body.display === 'object' && !Array.isArray(body.display) ? body.display as Record<string, unknown> : { text: prompt };
  const { kind: _k, time: _t, ...shown } = display;
  const log: unknown[] = [{ kind: 'user', ...shown, time: Math.floor(now / 1000) }];
  const enc = new TextEncoder();
  const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>();
  const out = writable.getWriter();
  const send = (o: unknown) => out.write(enc.encode(`${JSON.stringify(o)}\n`)).catch(() => {});

  const pump = async () => {
    let text = '';
    let thinking = '';
    let last = '';
    let done = null as AgentDone | null;
    await send({ ev: { k: 'start' } });
    const reader = upstream.body!.pipeThrough(new TextDecoderStream()).getReader();
    let buf = '';
    for (;;) {
      const { value, done: end } = await reader.read();
      if (end) break;
      buf += value;
      let nl: number;
      while ((nl = buf.indexOf('\n')) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        let o: { ev?: Record<string, any>; done?: AgentDone };
        try { o = JSON.parse(line); } catch { continue; }
        if (o.done) { done = o.done; continue; }
        const ev = o.ev;
        if (!ev) continue;
        if (ev.k === 'session') continue;
        await send({ ev });
        if (ev.k === 'text_delta') text += ev.text;
        else if (ev.k === 'text_end') { if (text.trim()) { log.push({ kind: 'assistant', text }); last = text; } text = ''; }
        else if (ev.k === 'thinking_delta') thinking += ev.text;
        else if (ev.k === 'thinking_end') { if (thinking.trim()) log.push({ kind: 'thinking', text: thinking }); thinking = ''; }
        else if (ev.k === 'assistant' && ev.text?.trim()) { log.push({ kind: 'assistant', text: ev.text }); last = ev.text; }
        else if (ev.k === 'thinking' && ev.text?.trim()) log.push({ kind: 'thinking', text: ev.text });
        else if (ev.k === 'tool') log.push({ kind: 'tool', id: ev.id, name: ev.name, input: ev.input });
        else if (ev.k === 'tool_result') log.push({ kind: 'tool_result', id: ev.id, text: ev.text, isError: ev.isError, images: ev.images });
        else if (ev.k === 'meta') log.push({ kind: 'meta', text: ev.text });
        else if (ev.k === 'error') log.push({ kind: 'error', text: ev.text });
      }
    }
    await c.env.KV.delete(runKey(token));
    if (done) {
      const changed = Object.keys(done.changed ?? {}).filter(validPath);
      const deleted = (done.deleted ?? []).filter(validPath);
      if (changed.length || deleted.length) {
        try {
          await commitAgentChanges(c.env, projectId, user, done.changed, deleted, prompt);
          await send({ ev: { k: 'meta', text: `Đã lưu ${changed.length + deleted.length} tệp lên cloud` } });
        } catch (e) {
          const text = `Không lưu được thay đổi: ${(e as Error).message}`;
          log.push({ kind: 'error', text });
          await send({ ev: { k: 'error', text } });
        }
      }
      if (done.session && done.sessionLog) {
        await c.env.BUCKET.put(agentKey(projectId, `${cid}.session.json`), JSON.stringify({ id: done.session, log: done.sessionLog }));
      }
    }
    const prev = await c.env.BUCKET.get(agentKey(projectId, `${cid}.jsonl`));
    const prevText = prev ? await prev.text() : '';
    await c.env.BUCKET.put(agentKey(projectId, `${cid}.jsonl`), prevText + log.map((l) => JSON.stringify(l)).join('\n') + '\n');
    const fresh = await conversations(c.env, projectId);
    const i = fresh.findIndex((x) => x.id === cid);
    if (i >= 0) {
      fresh[i] = { ...fresh[i], updated: Date.now(), last: last.slice(0, 200), title: fresh[i].title || prompt.slice(0, 60), sessionId: done?.session ?? fresh[i].sessionId };
      await saveConversations(c.env, projectId, fresh);
    }
    await send({ ev: { k: 'end', code: done?.code ?? null, stderr: done?.stderr ?? '' } });
  };
  const run = pump().catch(async (e) => { await send({ ev: { k: 'error', text: String((e as Error).message ?? e) } }); await send({ ev: { k: 'end', code: null, stderr: '' } }); }).finally(() => out.close().catch(() => {}));
  try { c.executionCtx.waitUntil(run); } catch {}
  return new Response(readable, { headers: { 'content-type': 'application/x-ndjson', 'cache-control': 'no-store' } });
});

async function commitAgentChanges(env: Bindings, projectId: string, user: { id: string; name: string }, changed: Record<string, string>, deleted: string[], prompt: string) {
  const hashes: Record<string, string> = {};
  for (const [path, b64] of Object.entries(changed)) {
    if (!validPath(path)) continue;
    const bytes = fromBase64(b64);
    const hash = await sha256HexBytes(bytes.buffer as ArrayBuffer);
    await env.BUCKET.put(blobKey(projectId, hash), bytes, { httpMetadata: { contentType: 'application/octet-stream' } });
    await env.DB.prepare('INSERT INTO project_blobs (project_id, sha256, size, created_at) VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING')
      .bind(projectId, hash, bytes.length, Date.now()).run();
    hashes[path] = hash;
  }
  for (let attempt = 0; attempt < 3; attempt++) {
    const p = await env.DB.prepare('SELECT head FROM projects WHERE id = ?').bind(projectId).first<{ head: string | null }>();
    const parent = p?.head ?? null;
    const base = parent ? await readVersion(env, projectId, parent, true) : null;
    const files = { ...((base?.files ?? {}) as Record<string, string>), ...hashes };
    for (const d of deleted) delete files[d];
    const sorted = Object.fromEntries(Object.entries(files).sort(([x], [y]) => (x < y ? -1 : x > y ? 1 : 0)));
    const meta = (base?.meta ?? {}) as Record<string, unknown>;
    const now = Date.now();
    const id = `${String(now).padStart(13, '0')}-${randomToken(6)}`;
    const message = `AI: ${prompt.replace(/\s+/g, ' ').slice(0, 120)}`;
    const [, moved] = await env.DB.batch([
      env.DB.prepare('INSERT INTO project_versions (id, project_id, parent, author_id, message, meta, files, file_count, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)')
        .bind(id, projectId, parent, user.id, message, JSON.stringify(meta), JSON.stringify(sorted), Object.keys(sorted).length, now),
      env.DB.prepare('UPDATE projects SET head = ?, updated_at = ? WHERE id = ? AND head IS ?').bind(id, now, projectId, parent),
    ]);
    if (!moved.meta.changes) { await env.DB.prepare('DELETE FROM project_versions WHERE id = ?').bind(id).run(); continue; }
    await recordEvents(env, projectId, user, versionEvents(base ? { meta: base.meta as Record<string, unknown>, files: base.files as Record<string, string> } : null, meta, sorted), id, now);
    await tellRoom(env, projectId, '/notify', { type: 'head', head: id, author: user });
    return id;
  }
  throw new Error('conflict');
}
