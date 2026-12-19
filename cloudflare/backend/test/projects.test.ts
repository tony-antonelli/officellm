import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import { sha256HexBytes } from '../src/crypto';
import app from '../src/index';
import { keptVersions, pruneProject } from '../src/routes/projects';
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

  it('keeps comments in step with the commenter role and hides member emails from viewers', async () => {
    const owner = await user('vinh');
    const reader = await user('yen');
    const muted = await user('tuan');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Báo cáo' })).json()) as { id: string };

    const commenter = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'commenter' })).json()) as { token: string };
    await reader.json('/v1/invites/accept', 'POST', { token: commenter.token });
    const view = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'viewer' })).json()) as { token: string };
    await muted.json('/v1/invites/accept', 'POST', { token: view.token });

    const added = await reader.json(`/v1/projects/${p.id}/comments`, 'POST', { path: 'chuong-1.tex', line: 12, quote: '  câu này lặp ý  ', body: 'Bỏ bớt nhé.' });
    expect(added.status).toBe(201);
    const comment = (await added.json()) as { id: string; line: number; quote: string; resolved: boolean; author: { name: string } };
    expect(comment).toMatchObject({ line: 12, quote: 'câu này lặp ý', resolved: false, author: { name: 'yen' } });

    expect((await muted.json(`/v1/projects/${p.id}/comments`, 'POST', { path: 'a.tex', line: 1, body: 'x' })).status).toBe(403);
    expect((await muted.json(`/v1/projects/${p.id}/comments`, 'POST', { path: 'a.tex', line: 0, body: 'x' })).status).toBe(403);
    const longQuote = await reader.json(`/v1/projects/${p.id}/comments`, 'POST', { path: 'a.tex', line: 1, quote: 'q'.repeat(900), body: 'x' });
    expect(((await longQuote.json()) as { quote: string }).quote.length).toBe(400);

    const seenByViewer = (await (await muted.call(`/v1/projects/${p.id}/comments?path=chuong-1.tex`)).json()) as { comments: { id: string }[] };
    expect(seenByViewer.comments.map((c) => c.id)).toEqual([comment.id]);

    expect((await muted.json(`/v1/projects/${p.id}/comments/${comment.id}`, 'PATCH', { resolved: true })).status).toBe(403);
    expect((await reader.json(`/v1/projects/${p.id}/comments/${comment.id}`, 'PATCH', { body: 'Câu này lặp ý, bỏ đi.' })).status).toBe(200);
    expect((await muted.call(`/v1/projects/${p.id}/comments/${comment.id}`, { method: 'DELETE' })).status).toBe(403);
    expect((await reader.call(`/v1/projects/${p.id}/comments/${comment.id}`, { method: 'DELETE' })).status).toBe(204);

    const members = (await (await muted.call(`/v1/projects/${p.id}/members`)).json()) as { members: { name: string; email: string | null }[] };
    expect(members.members.find((m) => m.name === 'vinh')?.email).toBeNull();
    expect(members.members.find((m) => m.name === 'tuan')?.email).toBe('tuan@example.com');
  });

  it('threads replies, toggles reactions and notifies mentioned members', async () => {
    const owner = await user('lan');
    const helper = await user('minh');
    const outsider = await user('khoa');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Luận văn' })).json()) as { id: string };
    const inv = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'commenter' })).json()) as { token: string };
    await helper.json('/v1/invites/accept', 'POST', { token: inv.token });

    const root = (await (await owner.json(`/v1/projects/${p.id}/comments`, 'POST', {
      path: 'chuong-2.tex', line: 4, quote: 'đoạn này', body: `Nhờ @[minh](user:${helper.id}) và @[Biên tập](agent:editor) xem lại. @[khoa](user:${outsider.id})`,
    })).json()) as { id: string; mentions: { kind: string; id: string }[] };
    expect(root.mentions.map((m) => `${m.kind}:${m.id}`)).toEqual([`user:${helper.id}`, 'agent:editor', `user:${outsider.id}`]);

    const inbox = (await (await helper.call('/v1/notifications')).json()) as { unread: number; items: { id: string; kind: string; projectName: string; excerpt: string }[] };
    expect(inbox.unread).toBe(1);
    expect(inbox.items[0]).toMatchObject({ kind: 'mention', projectName: 'Luận văn' });
    expect(inbox.items[0].excerpt).toContain('@minh');
    expect(((await (await outsider.call('/v1/notifications')).json()) as { unread: number }).unread).toBe(0);

    await owner.json(`/v1/projects/${p.id}/comments/${root.id}`, 'PATCH', { resolved: true });
    const reply = await helper.json(`/v1/projects/${p.id}/comments`, 'POST', { parentId: root.id, body: 'Đã sửa.' });
    expect(reply.status).toBe(201);
    const r = (await reply.json()) as { id: string; parentId: string; path: string; line: number; quote: string };
    expect(r).toMatchObject({ parentId: root.id, path: 'chuong-2.tex', line: 4, quote: '' });
    const nested = (await (await owner.json(`/v1/projects/${p.id}/comments`, 'POST', { parentId: r.id, body: 'Cảm ơn' })).json()) as { parentId: string };
    expect(nested.parentId).toBe(root.id);

    const ownerInbox = (await (await owner.call('/v1/notifications')).json()) as { items: { kind: string }[] };
    expect(ownerInbox.items.map((i) => i.kind)).toEqual(['reply']);

    expect((await owner.json(`/v1/projects/${p.id}/comments/${r.id}/reactions`, 'POST', { emoji: '💩' })).status).toBe(400);
    const liked = (await (await owner.json(`/v1/projects/${p.id}/comments/${r.id}/reactions`, 'POST', { emoji: '👍' })).json()) as { reactions: unknown[] };
    expect(liked.reactions).toEqual([{ emoji: '👍', count: 1, mine: true, users: [{ id: owner.id, name: 'lan' }] }]);
    const listed = (await (await helper.call(`/v1/projects/${p.id}/comments?path=chuong-2.tex`)).json()) as { comments: { id: string; resolved: boolean; reactions: unknown[] }[] };
    expect(listed.comments.find((c) => c.id === r.id)?.reactions).toEqual([{ emoji: '👍', count: 1, mine: false, users: [{ id: owner.id, name: 'lan' }] }]);
    expect(listed.comments.find((c) => c.id === root.id)?.resolved).toBe(false);
    const unliked = (await (await owner.json(`/v1/projects/${p.id}/comments/${r.id}/reactions`, 'POST', { emoji: '👍' })).json()) as { reactions: unknown[] };
    expect(unliked.reactions).toEqual([]);

    expect((await helper.json('/v1/notifications/read', 'POST', {})).status).toBe(200);
    const after = (await (await helper.call('/v1/notifications')).json()) as { unread: number; items: { kind: string; read: boolean }[] };
    expect(after.unread).toBe(0);
    expect(after.items.map((i) => i.kind)).toEqual(['reaction', 'reply', 'mention']);

    expect(await (await helper.call('/v1/notifications/prefs')).json()).toEqual({ email: true, mailer: false });
    expect((await helper.json('/v1/notifications/prefs', 'PUT', { email: false })).status).toBe(200);
    expect(((await (await helper.call('/v1/notifications/prefs')).json()) as { email: boolean }).email).toBe(false);

    expect((await owner.call(`/v1/projects/${p.id}/comments/${root.id}`, { method: 'DELETE' })).status).toBe(204);
    const gone = (await (await owner.call(`/v1/projects/${p.id}/comments`)).json()) as { comments: unknown[] };
    expect(gone.comments).toEqual([]);
  });

  it('lists, revokes and marks invite codes and projects as read', async () => {
    const owner = await user('xuan');
    const guest = await user('wai');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Chung' })).json()) as { id: string };
    const made = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'editor' })).json()) as { id: string; token: string };

    const listed = (await (await owner.call(`/v1/projects/${p.id}/invites`)).json()) as { invites: { id: string; role: string; uses: number; expired: boolean }[] };
    expect(listed.invites).toEqual([expect.objectContaining({ id: made.id, role: 'editor', uses: 0, expired: false })]);
    expect((await guest.call(`/v1/projects/${p.id}/invites`)).status).toBe(404);

    await guest.json('/v1/invites/accept', 'POST', { token: made.token });
    const used = (await (await owner.call(`/v1/projects/${p.id}/invites`)).json()) as { invites: { uses: number }[] };
    expect(used.invites[0].uses).toBe(1);

    const outer = (await (await guest.call('/v1/projects')).json()) as { projects: { unread: boolean }[] };
    expect(outer.projects[0].unread).toBe(true);
    expect((await guest.json(`/v1/projects/${p.id}/seen`, 'POST', {})).status).toBe(200);
    const inner = (await (await guest.call('/v1/projects')).json()) as { projects: { unread: boolean }[] };
    expect(inner.projects[0].unread).toBe(false);

    await new Promise((r) => setTimeout(r, 5));
    expect((await owner.json(`/v1/projects/${p.id}/comments`, 'POST', { path: 'a.tex', line: 1, body: 'Xem lại nhé' })).status).toBe(201);
    const lit = (await (await guest.call('/v1/projects')).json()) as { projects: { unread: boolean }[] };
    expect(lit.projects[0].unread).toBe(true);

    expect((await owner.call(`/v1/projects/${p.id}/invites/${made.id}`, { method: 'DELETE' })).status).toBe(204);
    expect(((await (await owner.call(`/v1/projects/${p.id}/invites`)).json()) as { invites: unknown[] }).invites).toEqual([]);
    const dead = await (await user('xuan2')).json('/v1/invites/accept', 'POST', { token: made.token });
    expect(dead.status).toBe(410);
  });

  it('invites by email: looks up the person, mails a link bound to that address and opens once', async () => {
    const owner = await user('yen');
    const invitee = await user('zung');
    const other = await user('zeta');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Báo cáo' })).json()) as { id: string };

    const found = (await (await owner.call(`/v1/projects/${p.id}/invitee?email=ZUNG@example.com`)).json()) as { user: { name: string } | null; role: string | null; pending: boolean };
    expect(found).toMatchObject({ user: { name: 'zung' }, role: null, pending: false });
    const nobody = (await (await owner.call(`/v1/projects/${p.id}/invitee?email=ghost@example.com`)).json()) as { user: unknown };
    expect(nobody.user).toBeNull();
    expect((await owner.call(`/v1/projects/${p.id}/invitee?email=nope`)).status).toBe(400);
    expect((await invitee.call(`/v1/projects/${p.id}/invitee?email=zung@example.com`)).status).toBe(404);

    const sent: { to: string[]; html: string; text: string }[] = [];
    const realFetch = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      if (String(input).startsWith('https://api.resend.com/')) { sent.push(JSON.parse(String(init?.body))); return new Response('{}', { status: 200 }); }
      return realFetch(input, init);
    }) as typeof fetch;
    const mailEnv = { ...env, RESEND_API_KEY: 'k', RESEND_FROM: 'OfficeLLM <a@b.c>', PUBLIC_URL: 'https://api.test' };
    const ownerToken = (await createSession(env, owner.id, 'test')).token;
    let made: Response;
    try {
      made = await app.request(`${BASE}/v1/projects/${p.id}/invites/email`, {
        method: 'POST', headers: { authorization: `Bearer ${ownerToken}`, 'content-type': 'application/json' },
        body: JSON.stringify({ email: 'Zung@Example.com', role: 'commenter' }),
      }, mailEnv);
    } finally { globalThis.fetch = realFetch; }
    expect(made.status).toBe(201);
    const inv = (await made.json()) as { email: string; mailed: boolean; token?: string };
    expect(inv).toMatchObject({ email: 'zung@example.com', mailed: true });
    expect(inv.token).toBeUndefined();
    expect(sent).toHaveLength(1);
    expect(sent[0].to).toEqual(['zung@example.com']);
    const token = /open\/invite\?t=([A-Za-z0-9_-]+)/.exec(sent[0].text)?.[1];
    expect(token).toMatch(/^inv_/);

    const page = await app.request(`${BASE}/open/invite?t=${token}`, {}, env);
    expect(await page.text()).toContain(`officellm://invite?token=${token}`);

    const listed = (await (await owner.call(`/v1/projects/${p.id}/invites`)).json()) as { invites: { email: string; acceptedAt: number | null; inviteeName: string }[] };
    expect(listed.invites[0]).toMatchObject({ email: 'zung@example.com', acceptedAt: null, inviteeName: 'zung' });

    const peek = (await (await invitee.json('/v1/invites/preview', 'POST', { token })).json()) as Record<string, unknown>;
    expect(peek).toMatchObject({ projectName: 'Báo cáo', role: 'commenter', inviter: { name: 'yen' }, match: true, member: false, expired: false });
    expect(((await (await other.json('/v1/invites/preview', 'POST', { token })).json()) as { match: boolean }).match).toBe(false);
    expect((await other.json('/v1/invites/accept', 'POST', { token })).status).toBe(403);

    const joined = await invitee.json('/v1/invites/accept', 'POST', { token });
    expect(joined.status).toBe(200);
    expect(((await joined.json()) as { role: string }).role).toBe('commenter');
    expect((await invitee.json('/v1/invites/accept', 'POST', { token })).status).toBe(200);
    const after = (await (await owner.call(`/v1/projects/${p.id}/invites`)).json()) as { invites: { acceptedAt: number | null }[] };
    expect(after.invites[0].acceptedAt).toBeTypeOf('number');
    const again = await owner.json(`/v1/projects/${p.id}/invites/email`, 'POST', { email: 'zung@example.com' });
    expect(again.status).toBe(409);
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

    await env.DB.prepare('UPDATE project_blobs SET size = ? WHERE project_id = ? AND sha256 = ?').bind(101 * 1024 * 1024, p.id, h).run();
    const big = await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.tex': h, 'b.tex': h } });
    expect(big.status).toBe(413);
    expect(((await big.json()) as { error: string }).error).toBe('project_too_large');
    expect((await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.tex': h } })).status).toBe(201);
  });

  it('raises the project cap for members of a plan and reports limits', async () => {
    const owner = await user('khanh');
    const other = await user('lam');
    const MB = 1024 * 1024;
    const mine = (await (await owner.call('/v1/me/limits')).json()) as { plan: string | null; projectBytes: number; resourceBytes: number };
    expect(mine).toMatchObject({ plan: null, projectBytes: 200 * MB, resourceBytes: 100 * MB });
    await env.DB.prepare('INSERT INTO plans (email, plan, project_mb, created_at) VALUES (?, ?, ?, ?)').bind('khanh@example.com', 'pro', 1024, Date.now()).run();
    const raised = (await (await owner.call('/v1/me/limits')).json()) as { plan: string; projectBytes: number; resourceBytes: number };
    expect(raised).toMatchObject({ plan: 'pro', projectBytes: 1024 * MB, resourceBytes: 1024 * MB });
    expect(((await (await other.call('/v1/me/limits')).json()) as { projectBytes: number }).projectBytes).toBe(200 * MB);

    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Lớn' })).json()) as { id: string };
    const h = await upload(owner, p.id, 'to');
    await env.DB.prepare('UPDATE project_blobs SET size = ? WHERE project_id = ? AND sha256 = ?').bind(300 * MB, p.id, h).run();
    expect((await owner.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.bin': h } })).status).toBe(201);
    const four = await owner.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.bin': h, 'b.bin': h, 'c.bin': h, 'd.bin': h } });
    expect(four.status).toBe(409);
    const head = ((await (await owner.call(`/v1/projects/${p.id}/head`)).json()) as { head: { id: string } }).head.id;
    const over = await owner.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: head, files: { 'a.bin': h, 'b.bin': h, 'c.bin': h, 'd.bin': h } });
    expect(over.status).toBe(413);
    expect(((await (await owner.call(`/v1/projects/${p.id}/limits`)).json()) as { projectBytes: number }).projectBytes).toBe(1024 * MB);
    expect((await other.call(`/v1/projects/${p.id}/limits`)).status).toBe(404);
  });

  it('keeps an append-only audit log of what each member changed', async () => {
    const owner = await user('giang');
    const guest = await user('hoa');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Nhật ký' })).json()) as { id: string };
    const main = await upload(owner, p.id, 'main');
    const k1 = await upload(owner, p.id, 'k1');
    const k2 = await upload(owner, p.id, 'k2');
    const sk = await upload(owner, p.id, 'skill');
    const truth = [{ id: 't1', path: 'tri-thuc/Kho', label: 'Kho' }];
    const v1 = (await (await owner.json(`/v1/projects/${p.id}/versions`, 'POST', {
      parent: null, meta: { name: 'Nhật ký', truth },
      files: { 'main.tex': main, 'tri-thuc/Kho/1.md': k1, 'tri-thuc/Kho/2.md': k2, '.claude/skills/a/SKILL.md': sk },
    })).json()) as { id: string };
    const inv = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'editor' })).json()) as { token: string };
    expect((await guest.json('/v1/invites/accept', 'POST', { token: inv.token })).status).toBe(200);
    const v2 = await guest.json(`/v1/projects/${p.id}/versions`, 'POST', {
      parent: v1.id, meta: { name: 'Nhật ký', truth: [] }, files: { 'main.tex': main },
    });
    expect(v2.status).toBe(201);
    const v2id = ((await v2.json()) as { id: string }).id;

    const page = (await (await guest.call(`/v1/projects/${p.id}/events?limit=50`)).json()) as {
      events: { id: number; kind: string; title: string; actor: { name: string } | null; version: string | null; detail: Record<string, unknown> }[]; more: boolean;
    };
    const kinds = page.events.map((e) => e.kind);
    expect(kinds).toEqual(['skill.remove', 'truth.remove', 'member.join', 'invite.create', 'project.share']);
    const removed = page.events[1];
    expect(removed.actor?.name).toBe('hoa');
    expect(removed.title).toBe('Kho');
    expect(removed.version).toBe(v2id);
    expect(removed.detail).toEqual({ path: 'tri-thuc/Kho', files: 2 });

    const only = (await (await owner.call(`/v1/projects/${p.id}/events?kind=truth`)).json()) as { events: { kind: string }[] };
    expect(only.events.map((e) => e.kind)).toEqual(['truth.remove']);
    const older = (await (await owner.call(`/v1/projects/${p.id}/events?limit=2&before=${page.events[2].id}`)).json()) as { events: { kind: string }[]; more: boolean };
    expect(older.events.map((e) => e.kind)).toEqual(['invite.create', 'project.share']);
    expect(older.more).toBe(false);

    await expect(env.DB.prepare('UPDATE project_events SET kind = ? WHERE project_id = ?').bind('x', p.id).run()).rejects.toThrow();
    const stranger = await user('ivan');
    expect((await stranger.call(`/v1/projects/${p.id}/events`)).status).toBe(404);
  });

  it('keeps recent versions plus one per day', () => {
    const day = 86_400_000;
    const now = 100 * day;
    const rows = [
      ...Array.from({ length: 5 }, (_, i) => ({ id: `r${i}`, created_at: now - i * 1000 })),
      { id: 'd1a', created_at: now - day - 10 },
      { id: 'd1b', created_at: now - day - 20 },
      { id: 'd2', created_at: now - 2 * day - 5 },
      { id: 'old', created_at: now - 40 * day },
    ];
    const keep = keptVersions(rows, now, { recent: 3, days: 30, slack: 0, graceMs: 0 });
    expect([...keep].sort()).toEqual(['d1a', 'd2', 'r0', 'r1', 'r2'].sort());
  });

  it('prunes old versions and the blobs only they used', async () => {
    const a = await user('khanh');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Dọn' })).json()) as { id: string };
    let parent: string | null = null;
    const hashes: string[] = [];
    for (let i = 0; i < 6; i++) {
      const h = await upload(a, p.id, `noi dung ${i}`);
      hashes.push(h);
      const files: Record<string, string> = { 'main.tex': h };
      if (i > 0) files['chung.tex'] = hashes[0];
      const v = (await (await a.json(`/v1/projects/${p.id}/versions`, 'POST', { parent, files })).json()) as { id: string };
      parent = v.id;
    }
    const stray = await upload(a, p.id, 'chua commit');
    const fresh = await upload(a, p.id, 'vua tai len');
    const old = Date.now() - 2 * 3_600_000;
    await env.DB.prepare('UPDATE project_blobs SET created_at = ? WHERE project_id = ? AND sha256 != ?').bind(old, p.id, fresh).run();
    await env.DB.prepare('UPDATE project_versions SET created_at = created_at - ? WHERE project_id = ?').bind(40 * 86_400_000, p.id).run();

    const r = await pruneProject(env, p.id, { recent: 2, days: 30, slack: 0, graceMs: 3_600_000 });
    expect(r).toEqual({ versions: 4, blobs: 4 });
    const left = await env.DB.prepare('SELECT sha256 FROM project_blobs WHERE project_id = ?').bind(p.id).all<{ sha256: string }>();
    expect(left.results.map((x) => x.sha256).sort()).toEqual([hashes[0], hashes[4], hashes[5], fresh].sort());
    expect(await env.BUCKET.get(`projects/${p.id}/blobs/${hashes[1]}`)).toBeNull();
    expect(await env.BUCKET.get(`projects/${p.id}/blobs/${stray}`)).toBeNull();
    expect(await env.BUCKET.get(`projects/${p.id}/blobs/${hashes[0]}`)).not.toBeNull();
    const head = (await (await a.call(`/v1/projects/${p.id}/head`)).json()) as { head: { id: string } };
    expect(head.head.id).toBe(parent);
  });

  it('streams presence and new versions over the live socket', async () => {
    const owner = await user('lan');
    const guest = await user('minh');
    const p = (await (await owner.json('/v1/projects', 'POST', { name: 'Trực tiếp' })).json()) as { id: string };
    const inv = (await (await owner.json(`/v1/projects/${p.id}/invites`, 'POST', { role: 'editor' })).json()) as { token: string };
    await guest.json('/v1/invites/accept', 'POST', { token: inv.token });

    expect((await owner.call(`/v1/projects/${p.id}/live`)).status).toBe(426);
    const stranger = await user('nam');
    expect((await stranger.call(`/v1/projects/${p.id}/live`, { headers: { upgrade: 'websocket' } })).status).toBe(404);

    const connect = async (u: Awaited<ReturnType<typeof user>>) => {
      const res = await u.call(`/v1/projects/${p.id}/live?device=mac`, { headers: { upgrade: 'websocket' } });
      expect(res.status).toBe(101);
      const ws = res.webSocket!;
      const inbox: { type: string; [k: string]: unknown }[] = [];
      const waiters: (() => void)[] = [];
      ws.addEventListener('message', (e) => {
        inbox.push(JSON.parse(e.data as string));
        waiters.splice(0).forEach((f) => f());
      });
      ws.accept();
      const next = async (pred: (m: { type: string; [k: string]: unknown }) => boolean) => {
        for (let i = 0; i < 50; i++) {
          const hit = inbox.find(pred);
          if (hit) return hit;
          await new Promise<void>((r) => { waiters.push(r); setTimeout(r, 20); });
        }
        throw new Error('no message');
      };
      return { ws, next, inbox };
    };

    const a = await connect(owner);
    const b = await connect(guest);
    const both = (m: { type: string; people?: unknown }) => m.type === 'presence' && Array.isArray(m.people) && m.people.length === 2;
    const seen = (await a.next(both)) as unknown as { people: { name: string; device: string }[] };
    expect(seen.people.map((x) => x.name).sort()).toEqual(['lan', 'minh']);
    expect(seen.people[0].device).toBe('mac');

    b.ws.send(JSON.stringify({ type: 'focus', file: 'chuong-2.tex', line: 42 }));
    const focused = (await a.next((m) => m.type === 'presence' && (m.people as { name: string; file: string | null; line: number }[]).some((x) => x.name === 'minh' && x.file === 'chuong-2.tex'))) as unknown as { people: { name: string; line: number }[] };
    expect(focused.people.find((x) => x.name === 'minh')?.line).toBe(42);
    b.ws.send(JSON.stringify({ type: 'focus', file: 'chuong-2.tex', line: -3 }));
    const clamped = (await a.next((m) => m.type === 'presence' && (m.people as { name: string; line: number }[]).some((x) => x.name === 'minh' && x.line === 0))) as unknown as { people: { name: string; line: number }[] };
    expect(clamped.people.find((x) => x.name === 'minh')?.line).toBe(0);
    b.ws.send(JSON.stringify({ type: 'focus', file: null, line: 0, page: 7 }));
    const paged = (await a.next((m) => m.type === 'presence' && (m.people as { name: string; page: number }[]).some((x) => x.name === 'minh' && x.page === 7))) as unknown as { people: { name: string; page: number }[] };
    expect(paged.people.find((x) => x.name === 'minh')?.page).toBe(7);

    const h = await upload(owner, p.id, 'truc tiep');
    const v = (await (await owner.json(`/v1/projects/${p.id}/versions`, 'POST', { parent: null, files: { 'a.tex': h } })).json()) as { id: string };
    const got = (await b.next((m) => m.type === 'head')) as unknown as { head: string; author: { name: string } };
    expect(got.head).toBe(v.id);
    expect(got.author.name).toBe('lan');

    await owner.call(`/v1/projects/${p.id}/members/${guest.id}`, { method: 'DELETE' });
    await a.next((m) => m.type === 'presence' && (m.people as unknown[]).length === 1);
    a.ws.close();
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

describe('project builds', () => {
  it('keeps the latest build for members without a share link', async () => {
    const a = await user('build-owner');
    const b = await user('build-stranger');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Deck', kind: 'slides' })).json()) as { id: string };
    expect(((await (await a.call(`/v1/projects/${p.id}/build`)).json()) as { build: unknown }).build).toBeNull();
    expect((await a.call(`/v1/projects/${p.id}/build/file`)).status).toBe(404);
    expect((await a.call(`/v1/projects/${p.id}/share/build?kind=html`, { method: 'PUT', body: bytes('<p>v1</p>') })).status).toBe(200);
    const info = (await (await a.call(`/v1/projects/${p.id}/build`)).json()) as { build: { kind: string; size: number } };
    expect(info.build).toMatchObject({ kind: 'html', size: 9 });
    const file = await a.call(`/v1/projects/${p.id}/build/file`);
    expect(await file.text()).toBe('<p>v1</p>');
    expect(file.headers.get('content-security-policy')).toContain('sandbox');
    expect((await b.call(`/v1/projects/${p.id}/build/file`)).status).toBe(404);
    const on = (await (await a.call(`/v1/projects/${p.id}/share`, { method: 'POST' })).json()) as { token: string; build: { kind: string } };
    expect(on.build.kind).toBe('html');
    await a.call(`/v1/projects/${p.id}/share`, { method: 'DELETE' });
    expect(await (await a.call(`/v1/projects/${p.id}/build/file`)).text()).toBe('<p>v1</p>');
  });
});

describe('share links', () => {
  it('lets the owner share the latest build, serves it publicly and revokes it', async () => {
    const a = await user('chu');
    const b = await user('khach');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Báo cáo', kind: 'docs' })).json()) as { id: string };
    const off = (await (await a.call(`/v1/projects/${p.id}/share`)).json()) as { enabled: boolean };
    expect(off.enabled).toBe(false);
    expect((await b.call(`/v1/projects/${p.id}/share`, { method: 'POST' })).status).toBe(404);
    const on = (await (await a.call(`/v1/projects/${p.id}/share`, { method: 'POST' })).json()) as { enabled: boolean; token: string; url: string };
    expect(on.enabled).toBe(true);
    expect(on.url).toBe(`https://officellm.vn/s/${on.token}`);
    const again = (await (await a.call(`/v1/projects/${p.id}/share`, { method: 'POST' })).json()) as { token: string };
    expect(again.token).toBe(on.token);

    const info = await app.request(`${BASE}/v1/shared/${on.token}`, {}, env);
    expect(((await info.json()) as { build: unknown }).build).toBeNull();
    expect((await app.request(`${BASE}/v1/shared/${on.token}/file`, {}, env)).status).toBe(404);

    expect((await a.call(`/v1/projects/${p.id}/share/build?kind=exe`, { method: 'PUT', body: bytes('x') })).status).toBe(400);
    const put = await a.call(`/v1/projects/${p.id}/share/build?kind=pdf`, { method: 'PUT', body: bytes('%PDF-1.7 demo') });
    expect(put.status).toBe(200);
    const shown = (await (await app.request(`${BASE}/v1/shared/${on.token}`, {}, env)).json()) as { name: string; kind: string; build: { kind: string } };
    expect(shown.name).toBe('Báo cáo');
    expect(shown.build.kind).toBe('pdf');
    const file = await app.request(`${BASE}/v1/shared/${on.token}/file`, {}, env);
    expect(file.headers.get('content-type')).toBe('application/pdf');
    expect(await file.text()).toBe('%PDF-1.7 demo');

    await a.call(`/v1/projects/${p.id}/share/build?kind=html`, { method: 'PUT', body: bytes('<script>alert(1)</script>') });
    const html = await app.request(`${BASE}/v1/shared/${on.token}/file`, {}, env);
    expect(html.headers.get('content-security-policy')).toContain('sandbox allow-scripts');

    const stranger = (await (await b.call(`/v1/shared/${on.token}/access`)).json()) as { projectId: string | null; role: string | null };
    expect(stranger).toMatchObject({ projectId: null, role: null });
    const owner = (await (await a.call(`/v1/shared/${on.token}/access`)).json()) as { projectId: string; role: string };
    expect(owner).toMatchObject({ projectId: p.id, role: 'owner' });

    expect((await a.call(`/v1/projects/${p.id}/share`, { method: 'DELETE' })).status).toBe(200);
    expect((await app.request(`${BASE}/v1/shared/${on.token}`, {}, env)).status).toBe(404);
    expect((await app.request(`${BASE}/v1/shared/${on.token}/file`, {}, env)).status).toBe(404);
  });
});

describe('shared slide files', () => {
  it('redirects a top-level visit to the share page instead of rendering the html', async () => {
    const a = await user('chu2');
    const p = (await (await a.json('/v1/projects', 'POST', { name: 'Slides', kind: 'slides' })).json()) as { id: string };
    const on = (await (await a.call(`/v1/projects/${p.id}/share`, { method: 'POST' })).json()) as { token: string };
    await a.call(`/v1/projects/${p.id}/share/build?kind=html`, { method: 'PUT', body: bytes('<p>deck</p>') });
    const top = await app.request(`${BASE}/v1/shared/${on.token}/file`, { headers: { 'sec-fetch-dest': 'document' } }, env);
    expect(top.status).toBe(302);
    expect(top.headers.get('location')).toBe(`https://officellm.vn/s/${on.token}`);
    const framed = await app.request(`${BASE}/v1/shared/${on.token}/file`, { headers: { 'sec-fetch-dest': 'iframe' } }, env);
    expect(framed.status).toBe(200);
    expect(await framed.text()).toBe('<p>deck</p>');
    expect((await app.request(`${BASE}/v1/shared/${on.token}/file`, {}, env)).status).toBe(200);
  });
});

describe('cloud agent', () => {
  it('keeps conversations per project and needs the runtime to run a turn', async () => {
    const a = await user('agent-owner');
    const p = await (await a.json('/v1/projects', 'POST', { name: 'Agent' })).json() as { id: string };
    const conv = await (await a.json(`/v1/projects/${p.id}/agent/conversations`, 'POST', { purpose: 'chat' })).json() as { id: string; llm: string };
    expect(conv.llm).toBe('cloud');
    const list = await (await a.call(`/v1/projects/${p.id}/agent/conversations`)).json() as { conversations: { id: string }[] };
    expect(list.conversations.map((c) => c.id)).toEqual([conv.id]);
    const log = await (await a.call(`/v1/projects/${p.id}/agent/conversations/${conv.id}/log`)).json() as { log: unknown[] };
    expect(log.log).toEqual([]);
    const turn = await a.json(`/v1/projects/${p.id}/agent/conversations/${conv.id}/turn`, 'POST', { prompt: 'hi' });
    expect(turn.status).toBe(503);
    const b = await user('agent-stranger');
    expect((await b.call(`/v1/projects/${p.id}/agent/conversations`)).status).toBe(404);
  });

  it('rejects the model proxy without a live run token', async () => {
    const res = await app.request(`${BASE}/v1/agent/anthropic/v1/messages`, { method: 'POST', headers: { 'x-api-key': 'olm_run_aaaaaaaaaaaaaaaaaaaaaaaa' }, body: '{}' }, { ...env, AGENT_API_KEY: 'k' });
    expect(res.status).toBe(401);
  });
});
