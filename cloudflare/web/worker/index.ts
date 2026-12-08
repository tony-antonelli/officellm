interface Env {
  ASSETS: Fetcher;
  API: Fetcher;
  API_URL: string;
  DEV_LOGIN?: string;
}

const upstream = (env: Env, path: string, init?: RequestInit) => env.API.fetch(new Request(`${env.API_URL}${path}`, init));

const SESSION = 'olm_s';
const PKCE = 'olm_pkce';
const PROVIDER = /^(google|github)$/;
const STATIC = /^\/app\/(assets\/|favicon\.ico$|icon\.png$)/;
const API_PATH = /^\/app\/api\/(v1\/[A-Za-z0-9_\-./%]*)$/;

const b64url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const randomToken = (n: number) => b64url(crypto.getRandomValues(new Uint8Array(n)));
const challengeOf = async (verifier: string) => b64url(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier))));

function cookies(req: Request) {
  const out = new Map<string, string>();
  for (const part of (req.headers.get('cookie') ?? '').split(';')) {
    const i = part.indexOf('=');
    if (i > 0) out.set(part.slice(0, i).trim(), part.slice(i + 1).trim());
  }
  return out;
}

const cookie = (name: string, value: string, path: string, maxAge: number) =>
  `${name}=${value}; Path=${path}; Max-Age=${maxAge}; HttpOnly; Secure; SameSite=Lax`;

function redirect(to: string, setCookies: string[] = []) {
  const headers = new Headers({ location: to, 'cache-control': 'no-store' });
  for (const c of setCookies) headers.append('set-cookie', c);
  return new Response(null, { status: 302, headers });
}

async function start(env: Env, provider: string) {
  const state = randomToken(16);
  const verifier = randomToken(48);
  const q = new URLSearchParams({ web: '1', state, challenge: await challengeOf(verifier) });
  return redirect(`${env.API_URL}/auth/${provider}/start?${q}`, [cookie(PKCE, `${state}.${verifier}`, '/app/auth', 600)]);
}

async function callback(env: Env, req: Request, url: URL) {
  const clear = cookie(PKCE, '', '/app/auth', 0);
  const [state, verifier] = (cookies(req).get(PKCE) ?? '').split('.');
  const fail = (error: string) => redirect(`/app/login?error=${encodeURIComponent(error)}`, [clear]);
  if (!state || !verifier || url.searchParams.get('state') !== state) return fail('expired');
  const error = url.searchParams.get('error');
  if (error) return fail(error);
  const res = await upstream(env, '/auth/exchange', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ code: url.searchParams.get('code') ?? '', verifier, device: 'Web' }),
  });
  if (!res.ok) return fail('exchange');
  const { token, expiresAt } = await res.json<{ token: string; expiresAt: number }>();
  const maxAge = Math.max(0, Math.floor((expiresAt - Date.now()) / 1000));
  return redirect('/app/', [clear, cookie(SESSION, token, '/app', maxAge)]);
}

async function logout(env: Env, req: Request) {
  const token = cookies(req).get(SESSION);
  if (token) await upstream(env, '/auth/logout', { method: 'POST', headers: { authorization: `Bearer ${token}` } }).catch(() => null);
  return new Response(null, { status: 204, headers: { 'set-cookie': cookie(SESSION, '', '/app', 0) } });
}

async function api(env: Env, req: Request, path: string, search: string) {
  const token = cookies(req).get(SESSION);
  if (!token) return Response.json({ error: 'unauthorized' }, { status: 401 });
  const headers = new Headers({ authorization: `Bearer ${token}` });
  for (const h of ['content-type', 'if-none-match', 'accept']) {
    const v = req.headers.get(h);
    if (v) headers.set(h, v);
  }
  const hasBody = req.method !== 'GET' && req.method !== 'HEAD';
  const res = await upstream(env, `/${path}${search}`, { method: req.method, headers, body: hasBody ? req.body : undefined });
  const out = new Headers(res.headers);
  out.delete('set-cookie');
  if (!out.has('etag')) out.set('cache-control', 'no-store');
  out.append('content-security-policy', "frame-ancestors 'self'");
  out.set('x-frame-options', 'SAMEORIGIN');
  if (res.status === 401) out.append('set-cookie', cookie(SESSION, '', '/app', 0));
  return new Response(res.body, { status: res.status, headers: out });
}

async function shell(env: Env, req: Request) {
  const res = await env.ASSETS.fetch(new URL('/app/', req.url));
  const headers = new Headers(res.headers);
  headers.set('cache-control', 'no-store');
  return new Response(res.body, { status: res.status, headers });
}

async function route(req: Request, env: Env): Promise<Response> {
  const url = new URL(req.url);
  const path = url.pathname;
  if (path === '/' || path === '/app') return redirect('/app/');
  if (!path.startsWith('/app/')) return new Response('Not found', { status: 404 });
  const unsafe = req.method !== 'GET' && req.method !== 'HEAD';
  if (unsafe && req.headers.get('x-officellm') !== '1') return new Response('Forbidden', { status: 403 });
  const apiMatch = API_PATH.exec(path);
  if (apiMatch) return api(env, req, apiMatch[1], url.search);
  if (path === '/app/auth/logout' && req.method === 'POST') return logout(env, req);
  if (unsafe) return new Response('Method not allowed', { status: 405 });
  const startMatch = /^\/app\/auth\/([a-z]+)$/.exec(path);
  if (startMatch && PROVIDER.test(startMatch[1])) return start(env, startMatch[1]);
  if (path === '/app/auth/callback') return callback(env, req, url);
  if (path === '/app/auth/dev' && env.DEV_LOGIN === '1') {
    const token = url.searchParams.get('token') ?? '';
    if (!/^olm_[A-Za-z0-9_-]{16,128}$/.test(token)) return new Response('Bad token', { status: 400 });
    return redirect('/app/', [cookie(SESSION, token, '/app', 86_400)]);
  }
  if (path === '/app/auth/providers') {
    const r = await upstream(env, '/auth/providers');
    return new Response(r.body, { status: r.status, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } });
  }
  if (STATIC.test(path)) return env.ASSETS.fetch(req);
  return shell(env, req);
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const res = await route(req, env);
    const headers = new Headers(res.headers);
    headers.set('x-robots-tag', 'noindex, nofollow');
    if (!headers.has('x-frame-options')) headers.set('x-frame-options', 'DENY');
    headers.set('x-content-type-options', 'nosniff');
    headers.set('referrer-policy', 'same-origin');
    return new Response(res.body, { status: res.status, statusText: res.statusText, headers });
  },
} satisfies ExportedHandler<Env>;
