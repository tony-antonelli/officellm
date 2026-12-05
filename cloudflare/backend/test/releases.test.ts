import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { compareVersions, parseReleaseMeta } from '../src/routes/releases';

const BASE = 'https://api.test';
const auth = { authorization: 'Bearer admin-test-token' };
const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);
const meta = (over: Record<string, unknown>) =>
  encodeURIComponent(JSON.stringify({ target: 'darwin-aarch64', signature: 'sig', fileName: 'OfficeLLM.app.tar.gz', ...over }));

type Release = { id: string; version: string; target: string; enabled: boolean };
type Manifest = { version: string; notes: string; pub_date: string; url: string; signature: string };

const publish = async (channel: string, version: string, over: Record<string, unknown> = {}) => {
  const res = await call('/admin/app/releases', {
    method: 'PUT',
    headers: { ...auth, 'content-type': 'application/octet-stream', 'x-release-meta': meta({ channel, version, ...over }) },
    body: new TextEncoder().encode(`${channel}-${version}`),
  });
  expect(res.status).toBe(200);
  return ((await res.json()) as { release: Release }).release;
};

describe('app release versions', () => {
  it('orders semantic versions', () => {
    expect(compareVersions('0.1.1', '0.1.0')).toBe(1);
    expect(compareVersions('0.10.0', '0.9.9')).toBe(1);
    expect(compareVersions('0.1.0', '0.1.0')).toBe(0);
    expect(compareVersions('0.2.0-beta', '0.2.0')).toBe(-1);
    expect(compareVersions('0.2.0-beta', '0.1.9')).toBe(1);
    expect(parseReleaseMeta(meta({ version: '0.1' }))).toBeNull();
    expect(parseReleaseMeta(meta({ version: '0.1.0', target: 'darwin' }))).toBeNull();
    expect(parseReleaseMeta(meta({ version: '0.1.0', signature: '' }))).toBeNull();
    expect(parseReleaseMeta(meta({ version: '0.1.0', fileName: '../x' }))).toBeNull();
    expect(parseReleaseMeta(meta({ version: '0.1.0' }))).toMatchObject({ channel: 'stable', target: 'darwin-aarch64' });
  });
});

describe('app releases', () => {
  it('requires the admin token', async () => {
    expect((await call('/admin/app/releases')).status).toBe(401);
    expect((await call('/admin/app/releases', { method: 'PUT', body: 'x' })).status).toBe(401);
  });

  it('offers only a newer release for the same target', async () => {
    expect((await call('/v1/app/release/darwin-aarch64/0.1.0?channel=r-new')).status).toBe(204);
    const one = await publish('r-new', '0.1.1', { notes: 'Sửa sync' });
    await publish('r-new', '0.1.5', { target: 'windows-x86_64', fileName: 'OfficeLLM_0.1.5_x64-setup.exe' });

    const res = await call('/v1/app/release/darwin-aarch64/0.1.0?channel=r-new');
    expect(res.status).toBe(200);
    const m = (await res.json()) as Manifest;
    expect(m).toMatchObject({ version: '0.1.1', notes: 'Sửa sync', signature: 'sig' });
    expect(m.url).toBe(`${BASE}/v1/app/releases/${one.id}/OfficeLLM.app.tar.gz`);
    expect(Number.isNaN(Date.parse(m.pub_date))).toBe(false);

    expect((await call('/v1/app/release/darwin-aarch64/0.1.1?channel=r-new')).status).toBe(204);
    expect((await call('/v1/app/release/linux-x86_64/0.1.0?channel=r-new')).status).toBe(204);
    expect((await call('/v1/app/release/darwin/0.1.0')).status).toBe(400);

    const file = await call(new URL(m.url).pathname);
    expect(file.status).toBe(200);
    expect(await file.text()).toBe('r-new-0.1.1');
  });

  it('picks the highest version, skips disabled ones and refuses duplicates', async () => {
    await publish('r-pick', '0.2.0');
    const hi = await publish('r-pick', '0.10.0');
    await publish('r-pick', '0.3.0');
    const latest = async () => ((await (await call('/v1/app/release/darwin-aarch64/0.1.0?channel=r-pick')).json()) as Manifest).version;
    expect(await latest()).toBe('0.10.0');

    const off = await call(`/admin/app/releases/${hi.id}`, {
      method: 'PATCH',
      headers: { ...auth, 'content-type': 'application/json' },
      body: JSON.stringify({ enabled: false }),
    });
    expect(off.status).toBe(200);
    expect(await latest()).toBe('0.3.0');
    expect((await call(`/v1/app/releases/${hi.id}/OfficeLLM.app.tar.gz`)).status).toBe(404);

    const dup = await call('/admin/app/releases', {
      method: 'PUT',
      headers: { ...auth, 'x-release-meta': meta({ channel: 'r-pick', version: '0.3.0' }) },
      body: 'x',
    });
    expect(dup.status).toBe(409);

    expect((await call(`/admin/app/releases/${hi.id}`, { method: 'DELETE', headers: auth })).status).toBe(200);
    const list = (await (await call('/admin/app/releases?channel=r-pick', { headers: auth })).json()) as { releases: Release[] };
    expect(list.releases.map((r) => r.version).sort()).toEqual(['0.2.0', '0.3.0']);
  });
});
