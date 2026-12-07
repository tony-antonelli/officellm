import { env } from 'cloudflare:test';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createSession } from '../src/sessions';
import app from '../src/index';

const call = (path: string, init?: RequestInit) => app.request(`https://api.test${path}`, init, env);

async function signedIn(id: string) {
  const now = Date.now();
  await env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)')
    .bind(id, 'Free User', `${id}@example.com`, null, now, now).run();
  return (await createSession(env, id, 'test')).token;
}

const chat = (token: string, body: unknown) => call('/v1/free/chat/completions', {
  method: 'POST',
  headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
  body: JSON.stringify(body),
});

afterEach(() => vi.restoreAllMocks());

describe('free model proxy', () => {
  it('needs a signed-in user', async () => {
    const res = await call('/v1/free/chat/completions', { method: 'POST', body: '{}' });
    expect(res.status).toBe(401);
  });

  it('forwards to the router with the secret key and a locked model', async () => {
    const token = await signedIn('free-a');
    const seen: { url: string; auth: string | null; body: Record<string, unknown> }[] = [];
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      seen.push({ url, auth: new Headers(init?.headers).get('authorization'), body: JSON.parse(String(init?.body)) });
      return new Response('data: {"choices":[]}\n\ndata: [DONE]\n\n', { headers: { 'content-type': 'text/event-stream' } });
    });
    const res = await chat(token, { model: 'claude-opus-5-5', max_tokens: 100000, stream: true, messages: [{ role: 'user', content: 'hi' }] });
    expect(res.status).toBe(200);
    expect(res.headers.get('content-type')).toBe('text/event-stream');
    expect(await res.text()).toContain('[DONE]');
    expect(seen[0].url).toBe('https://router.test/v1/chat/completions');
    expect(seen[0].auth).toBe('Bearer router-secret');
    expect(seen[0].body.model).toBe('officellm');
    expect(seen[0].body.max_tokens).toBe(8192);
  });

  it('hides upstream errors and limits requests per minute', async () => {
    const token = await signedIn('free-b');
    vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response('router.secret.host exploded', { status: 500 }));
    const first = await chat(token, { messages: [] });
    expect(first.status).toBe(502);
    expect(await first.text()).not.toContain('router');
    await chat(token, { messages: [] });
    await chat(token, { messages: [] });
    const limited = await chat(token, { messages: [] });
    expect(limited.status).toBe(429);
    expect(((await limited.json()) as { error: { type: string } }).error.type).toBe('rate_limit_exceeded');
  });

  it('lists only the free model', async () => {
    const token = await signedIn('free-c');
    const res = await call('/v1/free/models', { headers: { authorization: `Bearer ${token}` } });
    expect(((await res.json()) as { data: { id: string }[] }).data.map((m) => m.id)).toEqual(['officellm']);
  });
});
