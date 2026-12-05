import { Hono } from 'hono';
import type { AppEnv } from '../env';
import { requireUser } from '../sessions';

type NoticeRow = { id: string; project_id: string | null; comment_id: string | null; actor_id: string | null; actor_name: string; kind: string; project_name: string; path: string | null; excerpt: string; read_at: number | null; created_at: number };

export const notifications = new Hono<AppEnv>();

notifications.use('*', requireUser);

notifications.get('/', async (c) => {
  const me = c.get('user').id;
  const limit = Math.min(Math.max(Number(c.req.query('limit')) || 50, 1), 200);
  const rows = await c.env.DB.prepare('SELECT * FROM notifications WHERE user_id = ? ORDER BY created_at DESC LIMIT ?')
    .bind(me, limit).all<NoticeRow>();
  const unread = await c.env.DB.prepare('SELECT COUNT(*) AS n FROM notifications WHERE user_id = ? AND read_at IS NULL')
    .bind(me).first<{ n: number }>();
  return c.json({
    unread: unread?.n ?? 0,
    items: rows.results.map((r) => ({
      id: r.id,
      kind: r.kind,
      projectId: r.project_id,
      projectName: r.project_name,
      commentId: r.comment_id,
      actor: r.actor_id ? { id: r.actor_id, name: r.actor_name } : null,
      path: r.path,
      excerpt: r.excerpt,
      read: r.read_at !== null,
      createdAt: r.created_at,
    })),
  });
});

notifications.post('/read', async (c) => {
  const me = c.get('user').id;
  const body = await c.req.json<{ ids?: unknown }>().catch(() => null);
  const now = Date.now();
  const ids = Array.isArray(body?.ids) ? body.ids.filter((v): v is string => typeof v === 'string').slice(0, 200) : null;
  if (ids && ids.length === 0) return c.json({ ok: true });
  if (ids) {
    await c.env.DB.prepare(`UPDATE notifications SET read_at = ? WHERE user_id = ? AND read_at IS NULL AND id IN (${ids.map(() => '?').join(',')})`)
      .bind(now, me, ...ids).run();
  } else {
    await c.env.DB.prepare('UPDATE notifications SET read_at = ? WHERE user_id = ? AND read_at IS NULL').bind(now, me).run();
  }
  return c.json({ ok: true });
});

notifications.get('/prefs', async (c) => {
  const row = await c.env.DB.prepare('SELECT email FROM notify_prefs WHERE user_id = ?').bind(c.get('user').id).first<{ email: number }>();
  return c.json({ email: row ? row.email === 1 : true, mailer: Boolean(c.env.RESEND_API_KEY && c.env.RESEND_FROM) });
});

notifications.put('/prefs', async (c) => {
  const body = await c.req.json<{ email?: unknown }>().catch(() => null);
  if (typeof body?.email !== 'boolean') return c.json({ error: 'invalid_prefs' }, 400);
  await c.env.DB.prepare('INSERT INTO notify_prefs (user_id, email, updated_at) VALUES (?, ?, ?) ON CONFLICT (user_id) DO UPDATE SET email = excluded.email, updated_at = excluded.updated_at')
    .bind(c.get('user').id, body.email ? 1 : 0, Date.now()).run();
  return c.json({ email: body.email, mailer: Boolean(c.env.RESEND_API_KEY && c.env.RESEND_FROM) });
});
