import { Hono } from 'hono';
import type { AppEnv } from '../env';
import { requireUser, revokeAllSessions } from '../sessions';
import { kickDevices } from '../devices';
import { findUser, identitiesOf } from '../users';
import { limitsFor } from '../limits';
import { deleteAllFiles } from './files';
import { deleteOwnedProjects } from './projects';

const MAX_SETTINGS = 64 * 1024;

export const me = new Hono<AppEnv>();

me.use('*', requireUser);

me.get('/', async (c) => {
  const user = c.get('user');
  return c.json({ ...user, providers: await identitiesOf(c.env, user.id) });
});

me.get('/limits', async (c) => c.json(await limitsFor(c.env, c.get('user').id)));

me.patch('/', async (c) => {
  const body = await c.req.json<{ name?: unknown }>().catch(() => null);
  const name = typeof body?.name === 'string' ? body.name.trim() : '';
  if (!name || name.length > 80) return c.json({ error: 'invalid_name' }, 400);
  const user = c.get('user');
  await c.env.DB.prepare('UPDATE users SET name = ?, updated_at = ? WHERE id = ?').bind(name, Date.now(), user.id).run();
  return c.json(await findUser(c.env, user.id));
});

me.delete('/', async (c) => {
  const user = c.get('user');
  await deleteAllFiles(c.env, user.id);
  await deleteOwnedProjects(c.env, user.id);
  await revokeAllSessions(c.env, user.id);
  await kickDevices(c.env, user.id);
  await c.env.DB.prepare('DELETE FROM users WHERE id = ?').bind(user.id).run();
  return c.body(null, 204);
});

me.get('/settings', async (c) => {
  const row = await c.env.DB.prepare('SELECT data, updated_at FROM user_settings WHERE user_id = ?')
    .bind(c.get('user').id).first<{ data: string; updated_at: number }>();
  return c.json({ settings: row ? JSON.parse(row.data) : {}, updatedAt: row?.updated_at ?? null });
});

me.put('/settings', async (c) => {
  const text = await c.req.text();
  if (text.length > MAX_SETTINGS) return c.json({ error: 'too_large' }, 413);
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    return c.json({ error: 'invalid_json' }, 400);
  }
  if (!data || typeof data !== 'object' || Array.isArray(data)) return c.json({ error: 'invalid_settings' }, 400);
  const now = Date.now();
  await c.env.DB.prepare(
    'INSERT INTO user_settings (user_id, data, updated_at) VALUES (?, ?, ?) ON CONFLICT (user_id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at',
  ).bind(c.get('user').id, JSON.stringify(data), now).run();
  return c.json({ settings: data, updatedAt: now });
});
