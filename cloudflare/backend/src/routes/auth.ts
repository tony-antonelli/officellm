import { Hono } from 'hono';
import { randomToken, safeEqual, sha256Base64Url } from '../crypto';
import { kickDevices } from '../devices';
import type { AppEnv, Bindings } from '../env';
import { configuredProviders, isProvider, PROVIDERS, type ProviderId } from '../providers';
import { createSession, requireUser, revokeSession } from '../sessions';
import { upsertFromProfile } from '../users';

const STATE_TTL = 600;
const CODE_TTL = 120;
const TOKEN_RE = /^[A-Za-z0-9_-]{16,128}$/;
const CHALLENGE_RE = /^[A-Za-z0-9_-]{43}$/;

type Pending = { provider: ProviderId; port: number; web?: boolean; webOrigin?: string; state: string; challenge: string };
type Grant = { userId: string; challenge: string };

const stateKey = (nonce: string) => `oauth:${nonce}`;
const codeKey = (code: string) => `grant:${code}`;

const origin = (env: Bindings, url: string) => (env.PUBLIC_URL || new URL(url).origin).replace(/\/+$/, '');

const callbackUrl = (env: Bindings, url: string, provider: ProviderId) => `${origin(env, url)}/auth/${provider}/callback`;

const loopback = (port: number, params: Record<string, string>) =>
  `http://127.0.0.1:${port}/callback?${new URLSearchParams(params).toString()}`;

const webOrigins = (env: Bindings) =>
  [env.WEB_URL ?? '', ...(env.WEB_DEV_ORIGINS ?? '').split(',')].map((o) => o.trim().replace(/\/+$/, '')).filter(Boolean);

const webCallback = (env: Bindings, pending: Pending, params: Record<string, string>) => {
  const base = pending.webOrigin && webOrigins(env).includes(pending.webOrigin) ? pending.webOrigin : (env.WEB_URL ?? '').replace(/\/+$/, '');
  return `${base}/app/auth/callback?${new URLSearchParams(params).toString()}`;
};

const back = (env: Bindings, pending: Pending, params: Record<string, string>) =>
  pending.web ? webCallback(env, pending, params) : loopback(pending.port, params);

const page = (title: string, body: string, status = 400) => new Response(
  `<!doctype html><meta charset="utf-8"><title>${title}</title><body style="font:15px system-ui;margin:15vh auto;max-width:420px;color:#333"><h2>${title}</h2><p>${body}</p></body>`,
  { status, headers: { 'content-type': 'text/html; charset=utf-8' } },
);

async function take<T>(kv: KVNamespace, key: string): Promise<T | null> {
  const v = await kv.get<T>(key, 'json');
  if (v) await kv.delete(key);
  return v;
}

export const auth = new Hono<AppEnv>();

auth.get('/providers', (c) => c.json({ providers: configuredProviders(c.env) }));

auth.get('/:provider/start', async (c) => {
  const provider = c.req.param('provider');
  if (!isProvider(provider)) return page('Unknown provider', 'This sign-in method is not supported.', 404);
  if (!PROVIDERS[provider].configured(c.env)) return page('Sign-in unavailable', `${provider} sign-in is not configured on this server.`, 503);
  const web = c.req.query('web') === '1' && !!c.env.WEB_URL;
  const port = web ? 0 : Number(c.req.query('port'));
  const state = c.req.query('state') ?? '';
  const challenge = c.req.query('challenge') ?? '';
  const portOk = web || (Number.isInteger(port) && port >= 1024 && port <= 65535);
  if (!portOk || !TOKEN_RE.test(state) || !CHALLENGE_RE.test(challenge)) {
    return page('Invalid request', 'Start signing in again from the OfficeLLM app.');
  }
  const requested = (c.req.query('origin') ?? '').replace(/\/+$/, '');
  if (web && requested && !webOrigins(c.env).includes(requested)) return page('Invalid request', 'This web address is not allowed to sign in.');
  const nonce = randomToken(24);
  const pending: Pending = { provider, port, state, challenge, ...(web ? { web } : {}), ...(web && requested ? { webOrigin: requested } : {}) };
  await c.env.KV.put(stateKey(nonce), JSON.stringify(pending), { expirationTtl: STATE_TTL });
  return c.redirect(PROVIDERS[provider].authorizeUrl(c.env, callbackUrl(c.env, c.req.url, provider), nonce), 302);
});

auth.get('/:provider/callback', async (c) => {
  const provider = c.req.param('provider');
  const nonce = c.req.query('state') ?? '';
  const pending = TOKEN_RE.test(nonce) ? await take<Pending>(c.env.KV, stateKey(nonce)) : null;
  if (!pending || pending.provider !== provider) {
    return page('Sign-in expired', 'This sign-in link has expired. Start again from the OfficeLLM app.');
  }
  const fail = (error: string) => c.redirect(back(c.env, pending, { error, state: pending.state }), 302);
  const providerError = c.req.query('error');
  if (providerError) return fail(providerError === 'access_denied' ? 'denied' : 'provider_error');
  const code = c.req.query('code');
  if (!code) return fail('provider_error');
  try {
    const profile = await PROVIDERS[pending.provider].profile(c.env, code, callbackUrl(c.env, c.req.url, pending.provider));
    const user = await upsertFromProfile(c.env, pending.provider, profile);
    const grant = randomToken(24);
    const g: Grant = { userId: user.id, challenge: pending.challenge };
    await c.env.KV.put(codeKey(grant), JSON.stringify(g), { expirationTtl: CODE_TTL });
    return c.redirect(back(c.env, pending, { code: grant, state: pending.state }), 302);
  } catch (e) {
    console.error('oauth callback failed', provider, e instanceof Error ? e.message : e);
    return fail('provider_error');
  }
});

auth.post('/exchange', async (c) => {
  const body = await c.req.json<{ code?: unknown; verifier?: unknown; device?: unknown }>().catch(() => null);
  const code = typeof body?.code === 'string' ? body.code : '';
  const verifier = typeof body?.verifier === 'string' ? body.verifier : '';
  if (!TOKEN_RE.test(code) || verifier.length < 43 || verifier.length > 128) {
    return c.json({ error: 'invalid_request' }, 400);
  }
  const grant = await take<Grant>(c.env.KV, codeKey(code));
  if (!grant || !safeEqual(await sha256Base64Url(verifier), grant.challenge)) {
    return c.json({ error: 'invalid_grant' }, 400);
  }
  const device = typeof body?.device === 'string' ? body.device : '';
  const session = await createSession(c.env, grant.userId, device);
  const user = await c.env.DB.prepare('SELECT id, name, email, avatar_url AS avatarUrl, created_at AS createdAt FROM users WHERE id = ?')
    .bind(grant.userId).first();
  return c.json({ ...session, user });
});

auth.post('/logout', requireUser, async (c) => {
  await revokeSession(c.env, c.get('sessionId'));
  await kickDevices(c.env, c.get('user').id, c.get('sessionId'));
  return c.body(null, 204);
});
