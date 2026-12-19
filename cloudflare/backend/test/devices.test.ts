import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { createSession } from '../src/sessions';

const BASE = 'https://api.test';
type Msg = { type: string; [k: string]: any };

async function person() {
  const id = crypto.randomUUID();
  await env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, NULL, NULL, 0, 0)').bind(id, 'lan').run();
  return { id, token: (await createSession(env, id, 'mac')).token, phone: (await createSession(env, id, 'Web')).token };
}

const connect = (token: string | null, query: string) =>
  app.request(`${BASE}/v1/devices/live?${query}`, { headers: { upgrade: 'websocket', ...(token ? { authorization: `Bearer ${token}` } : {}) } }, env);

async function join(token: string, query: string) {
  const res = await connect(token, query);
  expect(res.status).toBe(101);
  const ws = res.webSocket!;
  const inbox: Msg[] = [];
  let closed = 0;
  ws.addEventListener('message', (e) => inbox.push(JSON.parse(e.data as string)));
  ws.addEventListener('close', (e) => { closed = e.code; });
  ws.accept();
  const until = async <T>(f: () => T | undefined | 0 | false) => {
    for (let i = 0; i < 100; i++) {
      const v = f();
      if (v) return v;
      await new Promise((r) => setTimeout(r, 10));
    }
    throw new Error(`timeout: ${JSON.stringify(inbox)}`);
  };
  return {
    inbox, close: () => ws.close(1000, 'x'), send: (m: unknown) => ws.send(JSON.stringify(m)),
    got: (p: (m: Msg) => boolean) => until(() => inbox.find(p)),
    last: (p: (m: Msg) => boolean) => until(() => { const m = inbox.at(-1); return m && p(m) && m; }),
    code: () => until(() => closed),
  };
}

const MAC = 'mac-0000-0000-0000';
const mac = `role=device&id=${MAC}&name=${encodeURIComponent('Máy của Lan')}&os=macos`;
const seen = (online: boolean, enabled = true) => (m: Msg) => m.type === 'devices' && m.devices[0]?.online === online && m.devices[0]?.enabled === enabled;

describe('remote control of a computer', () => {
  it('needs an account, a socket and a valid device', async () => {
    const p = await person();
    expect((await connect(null, 'role=phone')).status).toBe(401);
    expect((await connect(p.token, 'role=device&id=x')).status).toBe(400);
    expect((await app.request(`${BASE}/v1/devices/live`, { headers: { authorization: `Bearer ${p.token}` } }, env)).status).toBe(426);
  });

  it('shows a computer going online, offline and off, and forgets it', async () => {
    const p = await person();
    const phone = await join(p.phone, 'role=phone');
    expect((await phone.got((m) => m.type === 'devices')).devices).toEqual([]);
    const one = await join(p.token, mac);
    expect((await one.got((m) => m.type === 'ready')).web).toBe('https://web.test');
    expect((await phone.last(seen(true))).devices[0].name).toBe('Máy của Lan');
    phone.send({ type: 'forget', id: MAC });
    phone.send({ type: 'msg', to: 'nobody', body: 0 });
    await phone.got((m) => m.type === 'missing');
    expect(phone.inbox.filter((m) => m.type === 'devices' && !m.devices.length)).toHaveLength(1);
    one.close();
    await phone.last(seen(false));
    const two = await join(p.token, mac);
    await phone.last(seen(true));
    two.send({ type: 'off' });
    expect(await two.code()).toBe(1000);
    await phone.last(seen(false, false));
    phone.send({ type: 'forget', id: MAC });
    await phone.last((m) => m.type === 'devices' && m.devices.length === 0);
  });

  it('relays both ways, only inside one account', async () => {
    const [p, other] = [await person(), await person()];
    const device = await join(p.token, mac);
    const phone = await join(p.phone, 'role=phone');
    const stranger = await join(other.phone, 'role=phone');
    phone.send({ type: 'msg', to: MAC, body: { op: 'hello' } });
    const m = await device.got((x) => x.type === 'msg');
    expect(m.body).toEqual({ op: 'hello' });
    device.send({ type: 'msg', to: m.from, body: { ok: true } });
    expect(await phone.got((x) => x.type === 'msg')).toEqual({ type: 'msg', from: MAC, body: { ok: true } });
    stranger.send({ type: 'msg', to: MAC, body: { op: 'hello' } });
    await stranger.got((x) => x.type === 'missing');
    expect(device.inbox.filter((x) => x.type === 'msg')).toHaveLength(1);
    expect(stranger.inbox[0].devices).toEqual([]);
    phone.close();
    expect((await device.got((x) => x.type === 'left')).id).toBe(m.from);
  });

  it('replaces an older connection and cuts a session that signs out', async () => {
    const p = await person();
    const phone = await join(p.phone, 'role=phone');
    const old = await join(p.token, mac);
    const now = await join(p.token, mac);
    expect(await old.code()).toBe(4010);
    await phone.last(seen(true));
    expect((await app.request(`${BASE}/auth/logout`, { method: 'POST', headers: { authorization: `Bearer ${p.phone}` } }, env)).status).toBe(204);
    expect(await phone.code()).toBe(4003);
    now.send({ type: 'msg', to: 'nobody', body: 1 });
    await now.got((x) => x.type === 'missing');
  });
});
