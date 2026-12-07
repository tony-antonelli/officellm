import { Hono } from 'hono';
import type { AppEnv, Bindings } from '../env';
import { requireUser } from '../sessions';

const MODEL = 'officellm';
const MAX_OUTPUT = 8192;
const MAX_BODY = 4 * 1024 * 1024;
const PER_MINUTE = 20;
const PER_DAY = 400;

export const free = new Hono<AppEnv>();

free.use('*', requireUser);

const fail = (message: string, type: string) => ({ error: { message, type } });

const ready = (env: Bindings) => !!env.FREE_ROUTER_URL && !!env.FREE_ROUTER_KEY;

async function bump(env: Bindings, key: string, limit: number, ttl: number) {
  const used = Number((await env.KV.get(key)) ?? '0');
  if (used >= limit) return false;
  await env.KV.put(key, String(used + 1), { expirationTtl: ttl });
  return true;
}

export async function allow(env: Bindings, user: string, now = Date.now()) {
  const minute = Math.floor(now / 60_000);
  const day = Math.floor(now / 86_400_000);
  if (!(await bump(env, `free:m:${user}:${minute}`, Number(env.FREE_PER_MINUTE ?? PER_MINUTE), 120))) return 'minute';
  if (!(await bump(env, `free:d:${user}:${day}`, Number(env.FREE_PER_DAY ?? PER_DAY), 172_800))) return 'day';
  return null;
}

free.get('/models', (c) => c.json({ object: 'list', data: [{ id: MODEL, object: 'model', owned_by: 'officellm' }] }));

free.post('/chat/completions', async (c) => {
  if (!ready(c.env)) return c.json(fail('Free models are not available right now.', 'unavailable'), 503);
  if (Number(c.req.header('content-length') ?? '0') > MAX_BODY) return c.json(fail('Request too large.', 'invalid_request_error'), 413);
  const body = await c.req.json<Record<string, unknown>>().catch(() => null);
  if (!body || typeof body !== 'object' || !Array.isArray(body.messages)) return c.json(fail('Invalid request.', 'invalid_request_error'), 400);
  const limited = await allow(c.env, c.get('user').id);
  if (limited) {
    const message = limited === 'day'
      ? 'Bạn đã dùng hết lượt miễn phí hôm nay. / You have used up today\'s free requests.'
      : 'Bạn gửi quá nhanh, đợi một phút rồi thử lại. / Too many requests, wait a minute and try again.';
    return c.json(fail(message, 'rate_limit_exceeded'), 429);
  }
  body.model = c.env.FREE_ROUTER_MODEL || MODEL;
  const asked = Number(body.max_tokens ?? body.max_completion_tokens ?? MAX_OUTPUT);
  body.max_tokens = Math.min(Number.isFinite(asked) && asked > 0 ? asked : MAX_OUTPUT, MAX_OUTPUT);
  delete body.max_completion_tokens;
  const base = c.env.FREE_ROUTER_URL!.replace(/\/+$/, '');
  const upstream = await fetch(`${base}/chat/completions`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${c.env.FREE_ROUTER_KEY}` },
    body: JSON.stringify(body),
  }).catch(() => null);
  if (!upstream) return c.json(fail('Free models are not reachable right now.', 'unavailable'), 502);
  if (!upstream.ok) {
    console.warn('free upstream', upstream.status);
    return c.json(fail(`Free model error (${upstream.status}).`, 'upstream_error'), upstream.status === 429 ? 429 : 502);
  }
  return new Response(upstream.body, {
    status: upstream.status,
    headers: { 'content-type': upstream.headers.get('content-type') ?? 'application/json', 'cache-control': 'no-store' },
  });
});
