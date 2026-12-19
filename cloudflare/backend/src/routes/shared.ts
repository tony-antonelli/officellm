import { Hono } from 'hono';
import type { AppEnv } from '../env';
import { requireUser } from '../sessions';
import { openRoom } from './remote';
import { BUILD_SANDBOX as SANDBOX, SHARE_TOKEN, shareByToken, shareKey, shareUrl } from '../shares';

export const shared = new Hono<AppEnv>();

shared.use('*', async (c, next) => {
  await next();
  c.res.headers.set('x-robots-tag', 'noindex, nofollow, noarchive');
});


shared.get('/:token', async (c) => {
  const token = c.req.param('token');
  if (!SHARE_TOKEN.test(token)) return c.json({ error: 'not_found' }, 404);
  const s = await shareByToken(c.env, token);
  if (!s) return c.json({ error: 'not_found' }, 404);
  c.header('cache-control', 'no-store');
  return c.json({
    name: s.name,
    kind: s.kind,
    updatedAt: s.updated_at,
    build: s.build_hash ? { kind: s.build_kind, hash: s.build_hash, size: s.build_size, builtAt: s.built_at } : null,
  });
});

shared.get('/:token/file', async (c) => {
  const token = c.req.param('token');
  if (!SHARE_TOKEN.test(token)) return c.json({ error: 'not_found' }, 404);
  const s = await shareByToken(c.env, token);
  if (!s?.build_hash) return c.json({ error: 'not_found' }, 404);
  const dest = c.req.header('sec-fetch-dest');
  if (s.build_kind !== 'pdf' && dest && dest !== 'iframe' && dest !== 'empty') return c.redirect(shareUrl(c.env, token), 302);
  const obj = await c.env.BUCKET.get(shareKey(s.project_id));
  if (!obj) return c.json({ error: 'not_found' }, 404);
  const pdf = s.build_kind === 'pdf';
  const headers: Record<string, string> = {
    'content-type': pdf ? 'application/pdf' : 'text/html; charset=utf-8',
    'content-length': String(obj.size),
    'cache-control': 'public, max-age=60',
    etag: `"${s.build_hash}"`,
    'x-content-type-options': 'nosniff',
    'referrer-policy': 'no-referrer',
  };
  if (pdf) headers['content-disposition'] = `inline; filename="${encodeURIComponent(s.name || 'document')}.pdf"`;
  else headers['content-security-policy'] = SANDBOX;
  if (c.req.header('if-none-match') === headers.etag) return new Response(null, { status: 304, headers: { etag: headers.etag } });
  return new Response(obj.body, { headers });
});

shared.post('/:token/remote', async (c) => {
  const token = c.req.param('token');
  if (!SHARE_TOKEN.test(token)) return c.json({ error: 'not_found' }, 404);
  const s = await shareByToken(c.env, token);
  if (s?.kind !== 'slides' || s.build_kind !== 'html') return c.json({ error: 'not_found' }, 404);
  const { success } = await c.env.SHARE_REMOTES.limit({ key: s.project_id });
  if (!success) return c.json({ error: 'busy' }, 429);
  return openRoom(c);
});

shared.get('/:token/access', requireUser, async (c) => {
  const token = c.req.param('token');
  if (!SHARE_TOKEN.test(token)) return c.json({ error: 'not_found' }, 404);
  const s = await shareByToken(c.env, token);
  if (!s) return c.json({ error: 'not_found' }, 404);
  const m = await c.env.DB.prepare('SELECT role FROM project_members WHERE project_id = ? AND user_id = ?')
    .bind(s.project_id, c.get('user').id).first<{ role: string }>();
  return c.json({ projectId: m ? s.project_id : null, role: m?.role ?? null, name: s.name, kind: s.kind });
});
