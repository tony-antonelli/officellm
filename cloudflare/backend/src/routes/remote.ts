import { Hono, type Context } from 'hono';
import { randomToken } from '../crypto';
import type { AppEnv, Bindings } from '../env';
import { REMOTE_HTML } from '../remote-page';
import { requireUser } from '../sessions';

const ROOM = /^[A-Za-z0-9_-]{16,32}$/;

const room = (env: Bindings, id: string) => env.REMOTES.get(env.REMOTES.idFromName(id));
const origin = (env: Bindings, url: string) => (env.PUBLIC_URL || new URL(url).origin).replace(/\/+$/, '');

export async function openRoom(c: Context<AppEnv>) {
  const id = randomToken(12);
  const host = randomToken(24);
  const pass = randomToken(16);
  const made = await room(c.env, id).fetch('https://remote/create', { method: 'POST', body: JSON.stringify({ host, pass }) });
  if (!made.ok) return c.json({ error: 'unavailable' }, 503);
  const base = origin(c.env, c.req.url);
  c.header('cache-control', 'no-store');
  return c.json({ host, url: `${base}/r#${id}.${pass}`, socket: `${base.replace(/^http/, 'ws')}/v1/remote/${id}` }, 201);
}

export const remote = new Hono<AppEnv>();

remote.post('/', requireUser, openRoom);

remote.get('/:id', async (c) => {
  if (c.req.header('upgrade')?.toLowerCase() !== 'websocket') return c.json({ error: 'expected_websocket' }, 426);
  const id = c.req.param('id');
  if (!ROOM.test(id)) return c.json({ error: 'not_found' }, 404);
  const res = await room(c.env, id).fetch('https://remote/connect', { headers: { upgrade: 'websocket' } });
  if (!res.webSocket) return c.json({ error: 'busy' }, 429);
  return new Response(null, { status: 101, webSocket: res.webSocket });
});

export const remotePage = new Hono<AppEnv>();

remotePage.get('/', (c) => {
  const nonce = randomToken(12);
  const socket = origin(c.env, c.req.url).replace(/^http/, 'ws');
  c.header('cache-control', 'no-store');
  c.header('referrer-policy', 'no-referrer');
  c.header('x-robots-tag', 'noindex, nofollow');
  c.header('content-security-policy',
    `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'unsafe-inline'; img-src 'self' data: https:; font-src data: https:; connect-src 'self' ${socket}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`);
  return c.html(REMOTE_HTML.replace('__NONCE__', nonce));
});
