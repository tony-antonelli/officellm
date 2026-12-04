import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import { sha256HexBytes } from '../src/crypto';
import app from '../src/index';
import { createSession } from '../src/sessions';

const BASE = 'https://api.test';

async function user(name: string) {
  const id = crypto.randomUUID();
  const now = Date.now();
  await env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, ?, NULL, ?, ?)')
    .bind(id, name, `${name}@example.com`, now, now).run();
  const { token } = await createSession(env, id, 'test');
  const call = (path: string, init: RequestInit = {}) =>
    app.request(`${BASE}${path}`, { ...init, headers: { authorization: `Bearer ${token}`, ...(init.headers ?? {}) } }, env);
  const json = (path: string, method: string, body: unknown) =>
    call(path, { method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  return { id, call, json };
}

const bytes = (s: string) => new TextEncoder().encode(s);
const hashOf = async (s: string) => sha256HexBytes(bytes(s).buffer as ArrayBuffer);

async function upload(u: Awaited<ReturnType<typeof user>>, project: string, text: string) {
  const h = await hashOf(text);
  const res = await u.call(`/v1/projects/${project}/blobs/${h}`, { method: 'PUT', body: bytes(text) });
  expect(res.status).toBe(201);
  return h;
}

describe('projects', () => {
  it('creates a project, pushes versions and rejects a stale parent', async () => {
    const a = await user('an');
    const created = await a.json('/v1/projects', 'POST', { name: 'Đồ án', kind: 'docs' });
    expect(created.status).toBe(201);
    const p = (await created.json()) as { id: string; role: string; head: null };
    expect(p.role).toBe('owner');

    const h1 = await hashOf('\\section{A}');
    const missing = await a.json(`/v1/projects/${p.id}/blobs/missing`, 'POST', { hashes: [h1] });
    expect(await missing.json()).toEqual({ missing: [h1] });

    const early = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'main.tex': h1 } });
    expect(early.status).toBe(400);

    await upload(a, p.id, '\\section{A}');
    const v1 = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, message: 'first', meta: { name: 'Đồ án 2' }, files: { 'main.tex': h1 } });
    expect(v1.status).toBe(201);
    const first = (await v1.json()) as { id: string; author: { name: string } };
    expect(first.author.name).toBe('an');

    const stale = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'main.tex': h1 } });
    expect(stale.status).toBe(409);
    expect(((await stale.json()) as { head: string }).head).toBe(first.id);

    const head = (await (await a.call(`/v1/projects/${p.id}/head`)).json()) as { project: { name: string }; head: { id: string; files: Record<string, string> } };
    expect(head.head.id).toBe(first.id);
    expect(head.head.files).toEqual({ 'main.tex': h1 });
    expect(head.project.name).toBe('Đồ án 2');

    const blob = await a.call(`/v1/projects/${p.id}/blobs/${h1}`);
    expect(await blob.text()).toBe('\\section{A}');
  });

  it('rejects a blob whose content does not match its hash and unsafe paths', async () => {
    const a = await user('binh');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'X' })).json()) as { id: string };
    const wrong = await a.call(`/v1/projects/${p.id}/blobs/${await hashOf('a')}`, { method: 'PUT', body: bytes('b') });
    expect(wrong.status).toBe(400);
    const h = await upload(a, p.id, 'a');
    const bad = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { '../x.tex': h } });
    expect(bad.status).toBe(400);
  });

  it('shares through an invite link with roles enforced', async () => {
    const owner = await user('chi');
    const guest = await user('dung');
    const stranger = await user('em');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Slide' })).json()) as { id: string };

    expect((await stranger.call(`/v1/projects/${p.id}/head`)).status).toBe(404);

    const inv = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'viewer' })).json()) as { token: string };
    const joined = await guest.json('/v1/invites/accept', 'POST', { token: inv.token });
    expect(joined.status).toBe(200);
    expect(((await joined.json()) as { role: string }).role).toBe('viewer');

    const listed = (await (await guest.call('/v1/projects')).json()) as { projects: { id: string; role: string; owner: string }[] };
    expect(listed.projects).toEqual([expect.objectContaining({ id: p.id, role: 'viewer', owner: 'chi' })]);

    expect((await guest.call(`/v1/projects/${p.id}/head`)).status).toBe(200);
    const h = await hashOf('x');
    expect((await guest.call(`/v1/projects/${p.id}/blobs/${h}`, { method: 'PUT', body: bytes('x') })).status).toBe(403);

    expect((await owner.json(`/v1/projects/${p.id}/members/${guest.id}`, 'PATCH', { role: 'editor' })).status).toBe(200);
    await upload(guest, p.id, 'x');
    expect((await guest.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'deck.json': h } })).status).toBe(201);

    const members = (await (await guest.call(`/v1/projects/${p.id}/members`)).json()) as { members: { name: string; role: string }[] };
    expect(members.members.map((m) => [m.name, m.role])).toEqual([['chi', 'owner'], ['dung', 'editor']]);

    expect((await guest.call(`/v1/projects/${p.id}/members/${guest.id}`, { method: 'DELETE' })).status).toBe(204);
    expect((await guest.call(`/v1/projects/${p.id}/head`)).status).toBe(404);
    expect((await stranger.json('/v1/invites/accept', 'POST', { token: 'inv_nope' })).status).toBe(410);
  });

  it('accepts gzip blobs, serves them back compressed and caps project size', async () => {
    const a = await user('hoa');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Nén' })).json()) as { id: string };
    const text = '\\section{Nén}\n'.repeat(500);
    const h = await hashOf(text);
    const gz = await new Response(new Blob([bytes(text)]).stream().pipeThrough(new CompressionStream('gzip'))).arrayBuffer();
    const put = await a.call(`/v1/projects/${p.id}/blobs/${h}`, { method: 'PUT', body: gz, headers: { 'x-blob-encoding': 'gzip' } });
    expect(put.status).toBe(201);
    const info = (await put.json()) as { size: number; stored: number };
    expect(info.size).toBe(bytes(text).byteLength);
    expect(info.stored).toBeLessThan(info.size);
    const got = await a.call(`/v1/projects/${p.id}/blobs/${h}`);
    expect(got.headers.get('x-blob-encoding')).toBe('gzip');
    const back = await new Response((await got.blob()).stream().pipeThrough(new DecompressionStream('gzip'))).text();
    expect(back).toBe(text);

    const bad = await a.call(`/v1/projects/${p.id}/blobs/${h}`, { method: 'PUT', body: bytes(text), headers: { 'x-blob-encoding': 'gzip' } });
    expect(bad.status).toBe(400);

    await env.DB.prepare('UPDATE project_blobs SET size = ? WHERE project_id = ? AND sha256 = ?').bind(20 * 1024 * 1024, p.id, h).run();
    const big = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.tex': h, 'b.tex': h } });
    expect(big.status).toBe(413);
    expect(((await big.json()) as { error: string }).error).toBe('project_too_large');
    expect((await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.tex': h } })).status).toBe(201);
  });

  it('deletes a project with its blobs', async () => {
    const a = await user('giang');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Tạm' })).json()) as { id: string };
    const h = await upload(a, p.id, 'tạm');
    expect((await a.call(`/v1/projects/${p.id}`, { method: 'DELETE' })).status).toBe(204);
    expect(await env.BUCKET.get(`projects/${p.id}/blobs/${h}`)).toBeNull();
    expect((await a.call(`/v1/projects/${p.id}/head`)).status).toBe(404);
  });
});
