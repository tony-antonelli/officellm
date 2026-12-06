import { Hono } from 'hono';
import type { AppEnv, Bindings } from '../env';
import { requireUser } from '../sessions';
import { limitsFor } from '../limits';

const MAX_KEY = 512;
const LIST_LIMIT = 1000;

const prefixOf = (userId: string) => `users/${userId}/`;

export const validPath = (p: string) =>
  p.length > 0
  && p.length <= MAX_KEY
  && !p.startsWith('/')
  && !p.includes('\\')
  && !/[\u0000-\u001f]/.test(p)
  && p.split('/').every((s) => s !== '' && s !== '.' && s !== '..');

const maxUpload = (env: Bindings) => {
  const n = Number(env.MAX_UPLOAD_MB);
  return (Number.isFinite(n) && n > 0 ? n : 100) * 1024 * 1024;
};

const describe = (prefix: string, o: R2Object) => ({
  path: o.key.slice(prefix.length),
  size: o.size,
  etag: o.httpEtag,
  uploadedAt: o.uploaded.getTime(),
  contentType: o.httpMetadata?.contentType ?? null,
});

async function usedBytes(env: Bindings, prefix: string, skip: string) {
  let total = 0;
  let cursor: string | undefined;
  do {
    const page = await env.BUCKET.list({ prefix, cursor, limit: LIST_LIMIT });
    for (const o of page.objects) if (o.key !== skip) total += o.size;
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  return total;
}

export async function deleteAllFiles(env: Bindings, userId: string) {
  const prefix = prefixOf(userId);
  let cursor: string | undefined;
  do {
    const page = await env.BUCKET.list({ prefix, cursor, limit: LIST_LIMIT });
    if (page.objects.length) await env.BUCKET.delete(page.objects.map((o) => o.key));
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
}

export const files = new Hono<AppEnv>();

files.use('*', requireUser);

files.get('/', async (c) => {
  const prefix = prefixOf(c.get('user').id);
  const sub = c.req.query('prefix') ?? '';
  if (sub && (sub.includes('..') || sub.startsWith('/'))) return c.json({ error: 'invalid_prefix' }, 400);
  const page = await c.env.BUCKET.list({ prefix: prefix + sub, cursor: c.req.query('cursor') || undefined, limit: LIST_LIMIT, include: ['httpMetadata'] });
  return c.json({
    files: page.objects.map((o) => describe(prefix, o)),
    cursor: page.truncated ? page.cursor : null,
  });
});

files.put('/:path{.+}', async (c) => {
  const path = c.req.param('path');
  if (!validPath(path)) return c.json({ error: 'invalid_path' }, 400);
  const length = Number(c.req.header('content-length'));
  if (!Number.isFinite(length) || length < 0) return c.json({ error: 'length_required' }, 411);
  if (length > maxUpload(c.env)) return c.json({ error: 'too_large' }, 413);
  const body = c.req.raw.body;
  if (!body && length > 0) return c.json({ error: 'empty_body' }, 400);
  const prefix = prefixOf(c.get('user').id);
  const { resourceBytes } = await limitsFor(c.env, c.get('user').id);
  const used = await usedBytes(c.env, prefix, prefix + path);
  if (used + length > resourceBytes) return c.json({ error: 'quota_exceeded', limit: resourceBytes, used }, 413);
  const stored = await c.env.BUCKET.put(prefix + path, body ?? new Uint8Array(), {
    httpMetadata: { contentType: c.req.header('content-type') || 'application/octet-stream' },
    onlyIf: c.req.header('if-match') ? { etagMatches: c.req.header('if-match') } : undefined,
  });
  if (!stored) return c.json({ error: 'precondition_failed' }, 412);
  return c.json(describe(prefix, stored), 201);
});

files.get('/:path{.+}', async (c) => {
  const path = c.req.param('path');
  if (!validPath(path)) return c.json({ error: 'invalid_path' }, 400);
  const obj = await c.env.BUCKET.get(prefixOf(c.get('user').id) + path);
  if (!obj) return c.json({ error: 'not_found' }, 404);
  const headers = new Headers();
  obj.writeHttpMetadata(headers);
  headers.set('etag', obj.httpEtag);
  headers.set('content-length', String(obj.size));
  return new Response(obj.body, { headers });
});

files.delete('/:path{.+}', async (c) => {
  const path = c.req.param('path');
  if (!validPath(path)) return c.json({ error: 'invalid_path' }, 400);
  await c.env.BUCKET.delete(prefixOf(c.get('user').id) + path);
  return c.body(null, 204);
});
