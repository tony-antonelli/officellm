import { env } from 'cloudflare:test';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { randomToken, sha256Base64Url } from '../src/crypto';
import app from '../src/index';

const BASE = 'https://api.test';
const PORT = 50123;

type FakeProfile = { id: string; email: string; verified?: boolean; name: string };

const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);

function mockProviders(profile: FakeProfile) {
  return vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    if (url === 'https://oauth2.googleapis.com/token' || url === 'https://github.com/login/oauth/access_token') {
      return Response.json({ access_token: 'provider-token' });
    }
    if (url === 'https://openidconnect.googleapis.com/v1/userinfo') {
      return Response.json({ sub: profile.id, email: profile.email, email_verified: profile.verified ?? true, name: profile.name, picture: 'https://img/a.png' });
    }
    if (url === 'https://api.github.com/user') {
      return Response.json({ id: Number(profile.id), login: 'octo', name: profile.name, avatar_url: 'https://img/g.png', email: null });
    }
    if (url === 'https://api.github.com/user/emails') {
      return Response.json([{ email: profile.email, primary: true, verified: profile.verified ?? true }]);
    }
    return new Response('unexpected', { status: 500 });
  });
}

async function startLogin(provider: string) {
  const verifier = randomToken(48);
  const state = randomToken(16);
  const challenge = await sha256Base64Url(verifier);
  const res = await call(`/auth/${provider}/start?port=${PORT}&state=${state}&challenge=${challenge}`);
  expect(res.status).toBe(302);
  const to = new URL(res.headers.get('location')!);
  return { verifier, state, nonce: to.searchParams.get('state')!, redirectUri: to.searchParams.get('redirect_uri')!, to };
}

async function finishCallback(provider: string, nonce: string, query = 'code=provider-code') {
  const res = await call(`/auth/${provider}/callback?${query}&state=${nonce}`);
  expect(res.status).toBe(302);
  return new URL(res.headers.get('location')!);
}

async function login(provider: string, profile: FakeProfile) {
  mockProviders(profile);
  const s = await startLogin(provider);
  const back = await finishCallback(provider, s.nonce);
  const res = await call('/auth/exchange', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ code: back.searchParams.get('code'), verifier: s.verifier, device: 'test' }),
  });
  expect(res.status).toBe(200);
  return (await res.json()) as { token: string; expiresAt: number; user: { id: string; name: string; email: string } };
}

const bearer = (token: string, extra: Record<string, string> = {}) => ({ authorization: `Bearer ${token}`, ...extra });

afterEach(() => vi.restoreAllMocks());

describe('auth', () => {
  it('lists configured providers', async () => {
    const res = await call('/auth/providers');
    expect(await res.json()).toEqual({ providers: ['google', 'github'] });
  });

  it('redirects to the provider with a server-side nonce', async () => {
    const s = await startLogin('google');
    expect(s.to.origin).toBe('https://accounts.google.com');
    expect(s.redirectUri).toBe(`${BASE}/auth/google/callback`);
    expect(s.nonce).not.toBe(s.state);
  });

  it('rejects malformed start requests', async () => {
    const cases = [
      '/auth/google/start?port=80&state=aaaaaaaaaaaaaaaa&challenge=' + 'a'.repeat(43),
      '/auth/google/start?port=50000&state=bad!&challenge=' + 'a'.repeat(43),
      '/auth/google/start?port=50000&state=aaaaaaaaaaaaaaaa&challenge=short',
    ];
    for (const path of cases) expect((await call(path)).status, path).toBe(400);
    expect((await call('/auth/facebook/start')).status).toBe(404);
  });

  it('sends web sign-ins back to the web app', async () => {
    mockProviders({ id: 'g-web', email: 'w@example.com', name: 'Web' });
    const verifier = randomToken(48);
    const state = randomToken(16);
    const challenge = await sha256Base64Url(verifier);
    const start = await call(`/auth/google/start?web=1&state=${state}&challenge=${challenge}`);
    expect(start.status).toBe(302);
    const nonce = new URL(start.headers.get('location')!).searchParams.get('state')!;
    const back = await finishCallback('google', nonce);
    expect(`${back.origin}${back.pathname}`).toBe('https://web.test/app/auth/callback');
    expect(back.searchParams.get('state')).toBe(state);
    const res = await call('/auth/exchange', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code: back.searchParams.get('code'), verifier, device: 'web' }),
    });
    expect(res.status).toBe(200);
  });

  it('sends web sign-ins back to an allowed dev origin only', async () => {
    mockProviders({ id: 'g-dev', email: 'd@example.com', name: 'Dev' });
    const state = randomToken(16);
    const challenge = await sha256Base64Url(randomToken(48));
    const bad = await call(`/auth/google/start?web=1&origin=${encodeURIComponent('https://evil.test')}&state=${state}&challenge=${challenge}`);
    expect(bad.status).toBe(400);
    const start = await call(`/auth/google/start?web=1&origin=${encodeURIComponent('http://localhost:5173')}&state=${state}&challenge=${challenge}`);
    expect(start.status).toBe(302);
    const nonce = new URL(start.headers.get('location')!).searchParams.get('state')!;
    const back = await finishCallback('google', nonce);
    expect(`${back.origin}${back.pathname}`).toBe('http://localhost:5173/app/auth/callback');
  });

  it('signs in with Google and returns the profile', async () => {
    const { token, user } = await login('google', { id: 'g-1', email: 'a@example.com', name: 'An' });
    expect(token.startsWith('olm_')).toBe(true);
    expect(user).toMatchObject({ name: 'An', email: 'a@example.com' });
    const me = await (await call('/v1/me', { headers: bearer(token) })).json() as { id: string; providers: { provider: string }[] };
    expect(me.id).toBe(user.id);
    expect(me.providers.map((p) => p.provider)).toEqual(['google']);
  });

  it('links GitHub to the same user when the verified email matches', async () => {
    const g = await login('google', { id: 'g-2', email: 'b@example.com', name: 'Bình' });
    vi.restoreAllMocks();
    const h = await login('github', { id: '42', email: 'b@example.com', name: 'Bình GH' });
    expect(h.user.id).toBe(g.user.id);
    const me = await (await call('/v1/me', { headers: bearer(h.token) })).json() as { providers: { provider: string }[] };
    expect(me.providers.map((p) => p.provider)).toEqual(['google', 'github']);
  });

  it('does not link accounts on an unverified email', async () => {
    const g = await login('google', { id: 'g-3', email: 'c@example.com', name: 'C' });
    vi.restoreAllMocks();
    const h = await login('github', { id: '43', email: 'c@example.com', verified: false, name: 'C' });
    expect(h.user.id).not.toBe(g.user.id);
  });

  it('returns the same user on a second sign-in', async () => {
    const a = await login('google', { id: 'g-4', email: 'd@example.com', name: 'D' });
    vi.restoreAllMocks();
    const b = await login('google', { id: 'g-4', email: 'd@example.com', name: 'D' });
    expect(b.user.id).toBe(a.user.id);
  });

  it('accepts a grant only once and only with the right verifier', async () => {
    mockProviders({ id: 'g-5', email: 'e@example.com', name: 'E' });
    const s = await startLogin('google');
    const back = await finishCallback('google', s.nonce);
    const code = back.searchParams.get('code');
    const exchange = (verifier: string) => call('/auth/exchange', {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code, verifier }),
    });
    expect((await exchange(randomToken(48))).status).toBe(400);
    expect((await exchange(s.verifier)).status).toBe(400);
  });

  it('returns the app state with the grant and refuses a reused nonce', async () => {
    mockProviders({ id: 'g-6', email: 'f@example.com', name: 'F' });
    const s = await startLogin('google');
    const back = await finishCallback('google', s.nonce);
    expect(back.origin).toBe(`http://127.0.0.1:${PORT}`);
    expect(back.searchParams.get('state')).toBe(s.state);
    const again = await call(`/auth/google/callback?code=x&state=${s.nonce}`);
    expect(again.status).toBe(400);
  });

  it('sends a denied sign-in back to the app', async () => {
    const s = await startLogin('github');
    const back = await finishCallback('github', s.nonce, 'error=access_denied');
    expect(back.searchParams.get('error')).toBe('denied');
    expect(back.searchParams.get('state')).toBe(s.state);
  });

  it('reports provider failures to the app', async () => {
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response('nope', { status: 500 }));
    const s = await startLogin('google');
    const back = await finishCallback('google', s.nonce);
    expect(back.searchParams.get('error')).toBe('provider_error');
  });

  it('requires a valid token and revokes it on logout', async () => {
    expect((await call('/v1/me')).status).toBe(401);
    expect((await call('/v1/me', { headers: bearer('olm_nope') })).status).toBe(401);
    const { token } = await login('google', { id: 'g-7', email: 'g@example.com', name: 'G' });
    expect((await call('/auth/logout', { method: 'POST', headers: bearer(token) })).status).toBe(204);
    expect((await call('/v1/me', { headers: bearer(token) })).status).toBe(401);
  });
});

describe('profile and settings', () => {
  it('renames the user', async () => {
    const { token } = await login('google', { id: 'g-8', email: 'h@example.com', name: 'H' });
    const res = await call('/v1/me', { method: 'PATCH', headers: bearer(token, { 'content-type': 'application/json' }), body: JSON.stringify({ name: '  Hà  ' }) });
    expect(await res.json()).toMatchObject({ name: 'Hà' });
    const bad = await call('/v1/me', { method: 'PATCH', headers: bearer(token), body: JSON.stringify({ name: '' }) });
    expect(bad.status).toBe(400);
  });

  it('stores settings as an object', async () => {
    const { token } = await login('google', { id: 'g-9', email: 'i@example.com', name: 'I' });
    expect(await (await call('/v1/me/settings', { headers: bearer(token) })).json()).toEqual({ settings: {}, updatedAt: null });
    const put = await call('/v1/me/settings', { method: 'PUT', headers: bearer(token), body: JSON.stringify({ lang: 'en' }) });
    expect(put.status).toBe(200);
    expect(await (await call('/v1/me/settings', { headers: bearer(token) })).json()).toMatchObject({ settings: { lang: 'en' } });
    for (const body of ['[1]', 'not json', 'null']) {
      expect((await call('/v1/me/settings', { method: 'PUT', headers: bearer(token), body })).status, body).toBe(400);
    }
  });
});

describe('files', () => {
  const put = (token: string, path: string, text: string) => call(`/v1/files/${path}`, {
    method: 'PUT', headers: bearer(token, { 'content-type': 'text/plain', 'content-length': String(new TextEncoder().encode(text).length) }), body: text,
  });

  it('caps the total size of a user\'s files by plan', async () => {
    const a = await login('google', { id: 'g-quota', email: 'quota@example.com', name: 'Q' });
    vi.restoreAllMocks();
    await env.DB.prepare("INSERT INTO plans (email, plan, project_mb, created_at) VALUES ('quota@example.com', 'tiny', 1, 0)").run();
    const big = 'x'.repeat(600 * 1024);
    expect((await put(a.token, 'a.bin', big)).status).toBe(201);
    expect((await put(a.token, 'a.bin', big)).status).toBe(201);
    const over = await put(a.token, 'b.bin', big);
    expect(over.status).toBe(413);
    expect(((await over.json()) as { error: string }).error).toBe('quota_exceeded');
  });

  it('uploads, lists, downloads and deletes per user', async () => {
    const a = await login('google', { id: 'g-10', email: 'j@example.com', name: 'J' });
    vi.restoreAllMocks();
    const b = await login('google', { id: 'g-11', email: 'k@example.com', name: 'K' });

    expect((await put(a.token, 'projects/do-an/main.tex', 'xin chào')).status).toBe(201);
    const list = await (await call('/v1/files?prefix=projects/', { headers: bearer(a.token) })).json() as { files: { path: string; size: number }[] };
    expect(list.files).toEqual([expect.objectContaining({ path: 'projects/do-an/main.tex', size: 9, contentType: 'text/plain' })]);

    const got = await call('/v1/files/projects/do-an/main.tex', { headers: bearer(a.token) });
    expect(await got.text()).toBe('xin chào');
    expect(got.headers.get('content-type')).toBe('text/plain');

    expect((await call('/v1/files/projects/do-an/main.tex', { headers: bearer(b.token) })).status).toBe(404);
    expect((await (await call('/v1/files', { headers: bearer(b.token) })).json() as { files: unknown[] }).files).toEqual([]);

    expect((await call('/v1/files/projects/do-an/main.tex', { method: 'DELETE', headers: bearer(a.token) })).status).toBe(204);
    expect((await call('/v1/files/projects/do-an/main.tex', { headers: bearer(a.token) })).status).toBe(404);
  });

  it('rejects unsafe paths and oversized uploads', async () => {
    const { token } = await login('google', { id: 'g-12', email: 'l@example.com', name: 'L' });
    for (const p of ['a%2F..%2Fb', 'a//b', 'a/%2E%2E%2Fb', 'a%5Cb']) {
      expect((await put(token, p, 'x')).status, p).toBe(400);
    }
    const big = await call('/v1/files/big.bin', {
      method: 'PUT', headers: bearer(token, { 'content-length': String(200 * 1024 * 1024) }), body: 'x',
    });
    expect(big.status).toBe(413);
  });

  it('deletes the account with its files and sessions', async () => {
    const { token, user } = await login('google', { id: 'g-13', email: 'm@example.com', name: 'M' });
    await put(token, 'a.txt', 'a');
    expect((await call('/v1/me', { method: 'DELETE', headers: bearer(token) })).status).toBe(204);
    expect((await call('/v1/me', { headers: bearer(token) })).status).toBe(401);
    expect((await env.BUCKET.list({ prefix: `users/${user.id}/` })).objects).toEqual([]);
    expect(await env.DB.prepare('SELECT COUNT(*) AS n FROM identities WHERE user_id = ?').bind(user.id).first('n')).toBe(0);
  });
});
