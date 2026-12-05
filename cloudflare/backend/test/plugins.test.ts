import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { parsePluginMeta } from '../src/routes/plugins';

const BASE = 'https://api.test';
const ADMIN = 'admin-test-token';
const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);

const zip = (extra = '') => new Uint8Array([0x50, 0x4b, 0x03, 0x04, ...new TextEncoder().encode(`fake-zip${extra}`)]);
const meta = (over: Record<string, unknown> = {}) =>
  encodeURIComponent(JSON.stringify({ title: 'Sơ đồ UML', summary: 'PlantUML kiểu Visual Paradigm', version: '1.0.0', tags: ['uml'], files: 4, ...over }));

const publish = (id: string, platform: string, body: Uint8Array, m = meta(), token = ADMIN) =>
  call(`/admin/market/plugins/${id}?platform=${platform}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'x-plugin-meta': m, 'content-type': 'application/zip' },
    body,
  });

type Plugin = { id: string; version: string; platforms: string[]; size: number };

describe('plugin market', () => {
  it('rejects publishing without the admin token or with bad input', async () => {
    expect((await publish('uml', 'any', zip(), meta(), 'wrong')).status).toBe(401);
    expect((await publish('Bad Id', 'any', zip())).status).toBe(400);
    expect((await publish('uml', 'Mac OS', zip())).status).toBe(400);
    expect((await publish('uml', 'any', zip(), meta({ version: '' }))).status).toBe(400);
    expect((await publish('uml', 'any', new TextEncoder().encode('not a zip'))).status).toBe(400);
    expect(parsePluginMeta(undefined)).toBeNull();
  });

  it('serves the build for the asking machine and falls back to the universal one', async () => {
    expect((await publish('uml', 'darwin-aarch64', zip('-mac'))).status).toBe(200);
    expect((await publish('uml', 'windows-x86_64', zip('-win'))).status).toBe(200);

    const listed = (await (await call('/v1/market/plugins')).json()) as { plugins: Plugin[] };
    expect(listed.plugins[0]).toMatchObject({ id: 'uml', version: '1.0.0', platforms: ['darwin-aarch64', 'windows-x86_64'] });
    const linux = (await (await call('/v1/market/plugins?platform=linux-x86_64')).json()) as { plugins: Plugin[] };
    expect(linux.plugins).toEqual([]);

    const mac = await call('/v1/market/plugins/uml/archive?platform=darwin-aarch64');
    expect(mac.status).toBe(200);
    expect(mac.headers.get('x-plugin-platform')).toBe('darwin-aarch64');
    expect(new Uint8Array(await mac.arrayBuffer())).toEqual(zip('-mac'));
    const none = await call('/v1/market/plugins/uml/archive?platform=linux-x86_64');
    expect(none.status).toBe(404);
    expect(((await none.json()) as { error: string }).error).toBe('no_build');

    expect((await publish('uml', 'any', zip('-any'))).status).toBe(200);
    const fallback = await call('/v1/market/plugins/uml/archive?platform=linux-x86_64');
    expect(fallback.headers.get('x-plugin-platform')).toBe('any');
  });

  it('drops builds of an older version when a new one is published', async () => {
    await publish('tool', 'darwin-aarch64', zip('-1'));
    await publish('tool', 'windows-x86_64', zip('-1'));
    expect(await env.BUCKET.head('market/plugins/tool/windows-x86_64/1.0.0.zip')).not.toBeNull();

    const res = await publish('tool', 'darwin-aarch64', zip('-2'), meta({ version: '2.0.0' }));
    const { plugin } = (await res.json()) as { plugin: Plugin };
    expect(plugin).toMatchObject({ version: '2.0.0', platforms: ['darwin-aarch64'] });
    expect(await env.BUCKET.head('market/plugins/tool/darwin-aarch64/1.0.0.zip')).toBeNull();
    expect(await env.BUCKET.head('market/plugins/tool/windows-x86_64/1.0.0.zip')).toBeNull();
    expect((await call('/v1/market/plugins/tool/archive?platform=windows-x86_64')).status).toBe(404);

    const auth = { authorization: `Bearer ${ADMIN}` };
    expect((await call('/admin/market/plugins/tool/archive?platform=darwin-aarch64', { method: 'DELETE', headers: auth })).status).toBe(200);
    const after = (await (await call('/v1/market/plugins')).json()) as { plugins: Plugin[] };
    expect(after.plugins.map((p) => p.id)).not.toContain('tool');
    expect((await call('/admin/market/plugins/tool', { method: 'DELETE', headers: auth })).status).toBe(200);
    expect((await call('/v1/market/plugins/tool')).status).toBe(404);
  });
});
