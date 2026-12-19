import { Hono } from 'hono';
import { joinDevices } from '../devices';
import type { AppEnv } from '../env';
import { requireUser } from '../sessions';

const ID = /^[A-Za-z0-9-]{16,64}$/;

export const devices = new Hono<AppEnv>();

devices.get('/live', requireUser, async (c) => {
  if (c.req.header('upgrade')?.toLowerCase() !== 'websocket') return c.json({ error: 'expected_websocket' }, 426);
  const session = c.get('sessionId');
  const id = c.req.query('id') ?? '';
  const device = c.req.query('role') === 'device';
  if (device && !ID.test(id)) return c.json({ error: 'invalid_device' }, 400);
  const res = await joinDevices(c.env, c.get('user').id, device
    ? { role: 'device', id, name: (c.req.query('name') ?? '').trim().slice(0, 80) || 'OfficeLLM', os: (c.req.query('os') ?? '').slice(0, 20), session }
    : { role: 'phone', id: crypto.randomUUID(), session });
  if (!res.webSocket) return c.json({ error: 'unavailable' }, 503);
  return new Response(null, { status: 101, webSocket: res.webSocket });
});
