import { Hono } from 'hono';
import type { AppEnv } from '../env';

const DEFAULT_UPSTREAM = 'https://api.deepseek.com/anthropic';
const RUN_TOKEN = /^olm_run_[A-Za-z0-9_-]{16,64}$/;
const ALLOWED = /^\/v1\/(messages(\/count_tokens)?|models(\/[A-Za-z0-9._-]+)?)$/;
const FORWARD = ['content-type', 'anthropic-version', 'anthropic-beta', 'accept'];

export const agentProxy = new Hono<AppEnv>();

agentProxy.all('/anthropic/*', async (c) => {
  const key = c.env.AGENT_API_KEY;
  if (!key) return c.json({ error: 'agent_unavailable' }, 503);
  const token = c.req.header('x-api-key') ?? (c.req.header('authorization') ?? '').replace(/^Bearer\s+/i, '');
  if (!RUN_TOKEN.test(token) || !(await c.env.KV.get(`agentrun:${token}`))) return c.json({ type: 'error', error: { type: 'authentication_error', message: 'invalid run token' } }, 401);
  const url = new URL(c.req.url);
  const path = url.pathname.replace(/^.*\/anthropic/, '');
  if (!ALLOWED.test(path)) return c.json({ type: 'error', error: { type: 'not_found_error', message: 'not allowed' } }, 404);
  const headers = new Headers({ 'x-api-key': key, authorization: `Bearer ${key}` });
  for (const h of FORWARD) {
    const v = c.req.header(h);
    if (v) headers.set(h, v);
  }
  const upstream = (c.env.AGENT_API_URL || DEFAULT_UPSTREAM).replace(/\/+$/, '');
  const res = await fetch(`${upstream}${path}${url.search}`, {
    method: c.req.method,
    headers,
    body: c.req.method === 'GET' || c.req.method === 'HEAD' ? undefined : c.req.raw.body,
  });
  const out = new Headers();
  for (const h of ['content-type', 'request-id', 'anthropic-ratelimit-requests-remaining', 'retry-after']) {
    const v = res.headers.get(h);
    if (v) out.set(h, v);
  }
  return new Response(res.body, { status: res.status, headers: out });
});
