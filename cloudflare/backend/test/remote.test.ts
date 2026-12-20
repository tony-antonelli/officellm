import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { createSession } from '../src/sessions';

const BASE = 'https://api.test';
type Msg = { type: string; [k: string]: unknown };

async function open() {
  const id = crypto.randomUUID();
  await env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, NULL, NULL, 0, 0)').bind(id, 'lan').run();
  const { token } = await createSession(env, id, 'test');
  const res = await app.request(`${BASE}/v1/remote`, { method: 'POST', headers: { authorization: `Bearer ${token}` } }, env);
  expect(res.status).toBe(201);
  const r = (await res.json()) as { host: string; url: string; socket: string };
  return { ...r, pass: r.url.split('.').pop()!, path: new URL(r.socket).pathname };
}

async function join(path: string, hello: unknown) {
  const res = await app.request(`${BASE}${path}`, { headers: { upgrade: 'websocket' } }, env);
  expect(res.status).toBe(101);
  const ws = res.webSocket!;
  const inbox: Msg[] = [];
  let closed = 0;
  ws.addEventListener('message', (e) => inbox.push(JSON.parse(e.data as string)));
  ws.addEventListener('close', (e) => { closed = e.code; });
  ws.accept();
  ws.send(typeof hello === 'string' ? hello : JSON.stringify(hello));
  const until = async <T>(f: () => T | undefined | 0 | false) => {
    for (let i = 0; i < 100; i++) {
      const v = f();
      if (v) return v;
      await new Promise((r) => setTimeout(r, 10));
    }
    throw new Error(`timeout: ${JSON.stringify(inbox)}`);
  };
  return {
    ws, inbox, send: (m: unknown) => ws.send(JSON.stringify(m)),
    got: (p: (m: Msg) => boolean) => until(() => inbox.find(p)),
    code: () => until(() => closed),
  };
}

const PHONE = 'phone-aaaaaaaa';

describe('slide remote', () => {
  it('needs an account to open and hides the pass in the fragment', async () => {
    expect((await app.request(`${BASE}/v1/remote`, { method: 'POST' }, env)).status).toBe(401);
    const r = await open();
    const url = new URL(r.url);
    expect(url.pathname).toBe('/r');
    expect(url.search).toBe('');
    expect(url.hash).toContain(r.pass);
    expect(r.url).not.toContain(r.host);
    expect((await app.request(`${BASE}${r.path}`, {}, env)).status).toBe(426);
    expect((await app.request(`${BASE}/v1/remote/short`, { headers: { upgrade: 'websocket' } }, env)).status).toBe(404);
    expect(await (await join(`/v1/remote/${'x'.repeat(16)}`, { type: 'hello', secret: 'a', phone: PHONE })).code()).toBe(4008);
  });

  it('opens a room from a shared deck without an account, within a limit', async () => {
    const user = crypto.randomUUID();
    await env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, NULL, NULL, 0, 0)').bind(user, 'lan').run();
    const share = async (kind: string, build: string) => {
      const id = crypto.randomUUID();
      const token = `shr_${id.replace(/-/g, '')}`;
      await env.DB.prepare('INSERT INTO projects (id, owner_id, name, kind, created_at, updated_at) VALUES (?, ?, ?, ?, 0, 0)').bind(id, user, 'deck', kind).run();
      await env.DB.prepare('INSERT INTO project_shares (project_id, token, created_by, created_at) VALUES (?, ?, ?, 0)').bind(id, token, user).run();
      await env.DB.prepare('INSERT INTO project_builds (project_id, kind, hash, size, built_at) VALUES (?, ?, ?, 1, 0)').bind(id, build, 'a'.repeat(64)).run();
      return `${BASE}/v1/shared/${token}/remote`;
    };
    const ask = (url: string) => app.request(url, { method: 'POST' }, env);
    expect((await ask(await share('latex', 'pdf'))).status).toBe(404);
    expect((await ask(`${BASE}/v1/shared/shr_${'x'.repeat(24)}/remote`)).status).toBe(404);
    const url = await share('slides', 'html');
    const res = await ask(url);
    expect(res.status).toBe(201);
    const r = (await res.json()) as { host: string; url: string; socket: string };
    const host = await join(new URL(r.socket).pathname, { type: 'hello', secret: r.host });
    expect((await host.got((m) => m.type === 'ready')).control).toBe(false);
    const codes: number[] = [];
    for (let i = 0; i < 25; i++) codes.push((await ask(url)).status);
    expect(codes).toContain(429);
  });

  it('relays slides to the phone and commands to the presenter', async () => {
    const r = await open();
    const host = await join(r.path, { type: 'hello', secret: r.host });
    expect((await host.got((m) => m.type === 'ready')).control).toBe(false);
    const phone = await join(r.path, { type: 'hello', secret: r.pass, phone: PHONE });
    expect((await phone.got((m) => m.type === 'ready')).host).toBe(true);
    await host.got((m) => m.type === 'control' && m.on === true);

    host.send({ type: 'state', at: 2, total: 9, notes: 'Chào' });
    expect((await phone.got((m) => m.type === 'state')).notes).toBe('Chào');
    phone.send({ type: 'next', extra: 'x' });
    expect(await host.got((m) => m.type === 'next')).toEqual({ type: 'next' });
    phone.send({ type: 'bye' });
    phone.send({ type: 'state', at: 0 });
    phone.send({ type: 'prev' });
    await host.got((m) => m.type === 'prev');
    expect(host.inbox.some((m) => m.type === 'state' || m.type === 'bye')).toBe(false);

    phone.ws.close(1000, 'x');
    await host.got((m) => m.type === 'control' && m.on === false);
  });

  it('rejects wrong secrets and a second phone, and lets the same phone return', async () => {
    const r = await open();
    expect(await (await join(r.path, { type: 'hello', secret: 'nope', phone: PHONE })).code()).toBe(4001);
    expect(await (await join(r.path, 'rubbish')).code()).toBe(4001);
    const first = await join(r.path, { type: 'hello', secret: r.pass, phone: PHONE });
    await first.got((m) => m.type === 'ready');
    expect(await (await join(r.path, { type: 'hello', secret: r.pass, phone: 'phone-bbbbbbbb' })).code()).toBe(4009);
    const back = await join(r.path, { type: 'hello', secret: r.pass, phone: PHONE });
    await back.got((m) => m.type === 'ready');
    expect(await first.code()).toBe(4010);
  });

  it('ends the room for everyone when the presenter leaves', async () => {
    const r = await open();
    const host = await join(r.path, { type: 'hello', secret: r.host });
    await host.got((m) => m.type === 'ready');
    const phone = await join(r.path, { type: 'hello', secret: r.pass, phone: PHONE });
    await phone.got((m) => m.type === 'ready');
    host.send({ type: 'bye' });
    expect(await phone.code()).toBe(4008);
    expect(await (await join(r.path, { type: 'hello', secret: r.pass, phone: PHONE })).code()).toBe(4008);
  });

  it('serves the controller page with a strict policy', async () => {
    const res = await app.request(`${BASE}/r`, {}, env);
    expect(res.status).toBe(200);
    const nonce = res.headers.get('content-security-policy')!.match(/nonce-([^']+)/)![1];
    expect(res.headers.get('content-security-policy')).toContain('wss://api.test');
    const html = await res.text();
    expect(html).toContain(`nonce="${nonce}"`);
    const script = html.match(/<script nonce="[^"]*">([\s\S]*?)<\/script>/)![1];
    expect(() => new Function(script)).not.toThrow();
  });
});
