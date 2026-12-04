import { createMiddleware } from 'hono/factory';
import { randomToken, sha256Hex } from './crypto';
import type { AppEnv, Bindings } from './env';
import { findUser } from './users';

const TOKEN_PREFIX = 'olm_';
const CACHE_TTL = 300;
const TOUCH_EVERY_MS = 60 * 60 * 1000;

type Cached = { userId: string; expiresAt: number; lastSeenAt: number };

const cacheKey = (id: string) => `session:${id}`;

const sessionDays = (env: Bindings) => {
  const n = Number(env.SESSION_DAYS);
  return Number.isFinite(n) && n > 0 ? n : 90;
};

export async function createSession(env: Bindings, userId: string, device: string) {
  const token = TOKEN_PREFIX + randomToken(32);
  const id = await sha256Hex(token);
  const now = Date.now();
  const expiresAt = now + sessionDays(env) * 86_400_000;
  await env.DB.prepare('INSERT INTO sessions (id, user_id, device, created_at, last_seen_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)')
    .bind(id, userId, device.slice(0, 120), now, now, expiresAt).run();
  return { token, expiresAt };
}

async function lookup(env: Bindings, id: string): Promise<Cached | null> {
  const cached = await env.KV.get<Cached>(cacheKey(id), 'json');
  if (cached) return cached;
  const row = await env.DB.prepare('SELECT user_id, expires_at, last_seen_at FROM sessions WHERE id = ?')
    .bind(id).first<{ user_id: string; expires_at: number; last_seen_at: number }>();
  if (!row) return null;
  const s = { userId: row.user_id, expiresAt: row.expires_at, lastSeenAt: row.last_seen_at };
  await env.KV.put(cacheKey(id), JSON.stringify(s), { expirationTtl: CACHE_TTL });
  return s;
}

export async function revokeSession(env: Bindings, id: string) {
  await env.DB.prepare('DELETE FROM sessions WHERE id = ?').bind(id).run();
  await env.KV.delete(cacheKey(id));
}

export async function revokeAllSessions(env: Bindings, userId: string) {
  const r = await env.DB.prepare('SELECT id FROM sessions WHERE user_id = ?').bind(userId).all<{ id: string }>();
  await Promise.all(r.results.map((s) => env.KV.delete(cacheKey(s.id))));
  await env.DB.prepare('DELETE FROM sessions WHERE user_id = ?').bind(userId).run();
}

const unauthorized = (message: string) => Response.json({ error: 'unauthorized', message }, { status: 401 });

export const requireUser = createMiddleware<AppEnv>(async (c, next) => {
  const header = c.req.header('authorization') ?? '';
  const token = header.startsWith('Bearer ') ? header.slice(7).trim() : '';
  if (!token.startsWith(TOKEN_PREFIX)) return unauthorized('missing token');
  const id = await sha256Hex(token);
  const s = await lookup(c.env, id);
  const now = Date.now();
  if (!s || s.expiresAt <= now) {
    if (s) await revokeSession(c.env, id);
    return unauthorized('session expired');
  }
  const user = await findUser(c.env, s.userId);
  if (!user) {
    await revokeSession(c.env, id);
    return unauthorized('user not found');
  }
  if (now - s.lastSeenAt > TOUCH_EVERY_MS) {
    await c.env.DB.prepare('UPDATE sessions SET last_seen_at = ? WHERE id = ?').bind(now, id).run();
    await c.env.KV.delete(cacheKey(id));
  }
  c.set('user', user);
  c.set('sessionId', id);
  await next();
});
