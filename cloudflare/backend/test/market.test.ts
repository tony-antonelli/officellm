import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { parseMeta } from '../src/routes/market';

const BASE = 'https://api.test';
const ADMIN = 'admin-test-token';
const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);

const zip = (extra = '') => new Uint8Array([0x50, 0x4b, 0x03, 0x04, ...new TextEncoder().encode(`fake-zip${extra}`)]);
const meta = (over: Record<string, unknown> = {}) =>
  encodeURIComponent(JSON.stringify({ title: 'Quy cách PTIT', summary: 'Khung đồ án', description: 'Use when', version: '1.0.0', tags: ['ptit', 'latex'], files: 3, ...over }));

const publish = (id: string, body: Uint8Array, m = meta(), token = ADMIN) =>
  call(`/admin/market/skills/${id}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'x-skill-meta': m, 'content-type': 'application/zip' },
    body,
  });

describe('market', () => {
  it('rejects publishing without the admin token or with bad input', async () => {
    expect((await publish('ptit-do-an', zip(), meta(), 'wrong')).status).toBe(401);
    expect((await publish('Bad Id', zip())).status).toBe(400);
    expect((await publish('ok', zip(), meta({ version: '' }))).status).toBe(400);
    expect((await publish('ok', new TextEncoder().encode('not a zip'))).status).toBe(400);
  });

  it('publishes to R2, lists, searches, downloads and replaces old versions', async () => {
    const first = await publish('ptit-do-an', zip('-v1'));
    expect(first.status).toBe(200);
    const { skill } = (await first.json()) as { skill: { id: string; version: string; size: number; sha256: string; tags: string[] } };
    expect(skill).toMatchObject({ id: 'ptit-do-an', version: '1.0.0', tags: ['ptit', 'latex'] });
    expect(await env.BUCKET.head('market/skills/ptit-do-an/1.0.0.zip')).not.toBeNull();

    await publish('academic-prose', zip(), meta({ title: 'Văn phong học thuật', summary: 'Viết và rà văn phong', tags: ['writing'] }));
    const all = (await (await call('/v1/market/skills')).json()) as { skills: { id: string }[] };
    expect(all.skills.map((s) => s.id).sort()).toEqual(['academic-prose', 'ptit-do-an']);
    const found = (await (await call('/v1/market/skills?q=VĂN%20PHONG'.toLowerCase())).json()) as { skills: { id: string }[] };
    expect(found.skills.map((s) => s.id)).toEqual(['academic-prose']);
    const none = (await (await call('/v1/market/skills?q=%25')).json()) as { skills: unknown[] };
    expect(none.skills).toEqual([]);

    const archive = await call('/v1/market/skills/ptit-do-an/archive');
    expect(archive.status).toBe(200);
    expect(archive.headers.get('content-type')).toBe('application/zip');
    expect(archive.headers.get('x-skill-version')).toBe('1.0.0');
    expect(archive.headers.get('x-skill-sha256')).toBe(skill.sha256);
    expect(new Uint8Array(await archive.arrayBuffer())).toEqual(zip('-v1'));

    expect((await publish('ptit-do-an', zip('-v2'), meta({ version: '1.1.0' }))).status).toBe(200);
    expect(await env.BUCKET.head('market/skills/ptit-do-an/1.0.0.zip')).toBeNull();
    expect((await call('/v1/market/skills/ptit-do-an/archive')).headers.get('x-skill-version')).toBe('1.1.0');

    const del = await call('/admin/market/skills/ptit-do-an', { method: 'DELETE', headers: { authorization: `Bearer ${ADMIN}` } });
    expect(del.status).toBe(200);
    expect((await call('/v1/market/skills/ptit-do-an')).status).toBe(404);
    expect(await env.BUCKET.head('market/skills/ptit-do-an/1.1.0.zip')).toBeNull();
  });

  it('serves title, summary and description in the language of the app', async () => {
    const locales = { en: { title: 'PTIT thesis format', summary: 'Thesis frame', description: 'Use when writing' } };
    expect((await publish('ptit-locale', zip(), meta({ locales }))).status).toBe(200);
    const pick = async (headers: Record<string, string>) => {
      const { skills } = (await (await call('/v1/market/skills', { headers })).json()) as { skills: { id: string; title: string; summary: string; description: string }[] };
      return skills.find((s) => s.id === 'ptit-locale');
    };
    expect(await pick({ 'x-officellm-lang': 'en' })).toMatchObject(locales.en);
    expect(await pick({ 'x-officellm-lang': 'vi' })).toMatchObject({ title: 'Quy cách PTIT', summary: 'Khung đồ án' });
    expect(await pick({ 'x-officellm-lang': 'fr' })).toMatchObject({ title: 'Quy cách PTIT' });
    const one = (await (await call('/v1/market/skills/ptit-locale', { headers: { 'x-officellm-lang': 'en' } })).json()) as { skill: { title: string } };
    expect(one.skill.title).toBe('PTIT thesis format');
  });

  it('parses and bounds metadata', () => {
    expect(parseMeta(undefined)).toBeNull();
    expect(parseMeta('%7Bbroken')).toBeNull();
    const m = parseMeta(meta({ tags: ['a', '', 'b'], files: -1 }))!;
    expect(m.tags).toEqual(['a', 'b']);
    expect(m.files).toBe(0);
  });
});
