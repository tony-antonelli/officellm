import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { fitsRange, parsePublishMeta, validRange } from '../src/routes/bundles';

const BASE = 'https://api.test';
const auth = { authorization: 'Bearer admin-test-token' };
const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);
const zip = (tag: string) => new Uint8Array([0x50, 0x4b, 0x03, 0x04, ...new TextEncoder().encode(tag)]);
const meta = (over: Record<string, unknown>) => encodeURIComponent(JSON.stringify({ appVersion: '0.1.x', ...over }));

type Bundle = { id: string; version: string; enabled: boolean; force: boolean; appVersion: string };
type Update = { bundle: { id: string; version: string; url: string; sha256: string } | null; force: boolean };

const publish = async (channel: string, version: string, over: Record<string, unknown> = {}) => {
  const res = await call('/admin/app/bundles', {
    method: 'PUT',
    headers: { ...auth, 'content-type': 'application/zip', 'x-bundle-meta': meta({ channel, version, ...over }) },
    body: zip(`${channel}-${version}`),
  });
  expect(res.status).toBe(200);
  return ((await res.json()) as { bundle: Bundle }).bundle;
};
const check = async (channel: string, bundleId = '', appVersion = '0.1.0') =>
  (await (await call(`/v1/app/update?channel=${channel}&appVersion=${appVersion}&bundleId=${bundleId}`)).json()) as Update;
const post = (path: string, body?: unknown) =>
  call(path, { method: 'POST', headers: { ...auth, 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });

describe('app bundle ranges', () => {
  it('matches exact, wildcard and list ranges', () => {
    expect(fitsRange('*', '0.1.0')).toBe(true);
    expect(fitsRange('0.1.0', '0.1.0')).toBe(true);
    expect(fitsRange('0.1.0', '0.1.1')).toBe(false);
    expect(fitsRange('0.1.x', '0.1.7')).toBe(true);
    expect(fitsRange('0.x', '0.4.2')).toBe(true);
    expect(fitsRange('0.x', '1.0.0')).toBe(false);
    expect(fitsRange('0.1', '0.1.0')).toBe(false);
    expect(fitsRange('0.1.x, 0.2.0', '0.2.0')).toBe(true);
    expect(fitsRange('0.1.x', '0.1.3-beta')).toBe(true);
    expect(validRange('0.1.x')).toBe(true);
    expect(validRange('>=0.1')).toBe(false);
    expect(parsePublishMeta(meta({ version: 'v 1' }))).toBeNull();
    expect(parsePublishMeta(meta({ version: '1', appVersion: 'abc' }))).toBeNull();
    expect(parsePublishMeta(meta({ version: '1' }))).toMatchObject({ channel: 'stable', appVersion: '0.1.x', force: false });
  });
});

describe('app bundles', () => {
  it('requires the admin token', async () => {
    expect((await call('/admin/app/bundles')).status).toBe(401);
    expect((await call('/admin/app/channels/x/rollback', { method: 'POST' })).status).toBe(401);
  });

  it('serves the builtin UI until a bundle is activated', async () => {
    const one = await publish('t-builtin', '1');
    expect(await check('t-builtin')).toEqual({ channel: 't-builtin', bundle: null, force: false });
    expect((await post('/admin/app/channels/t-builtin/active', { id: one.id })).status).toBe(200);
    const up = await check('t-builtin');
    expect(up.bundle?.id).toBe(one.id);
    expect(up.bundle?.url).toBe(`${BASE}/v1/app/bundles/${one.id}/archive`);
    const archive = await call(`/v1/app/bundles/${one.id}/archive`);
    expect(archive.status).toBe(200);
    expect(archive.headers.get('x-bundle-sha256')).toBe(up.bundle?.sha256);
    await archive.arrayBuffer();
    expect(await check('t-builtin', one.id)).toMatchObject({ bundle: { id: one.id }, force: false });
  });

  it('rejects a version published twice on a channel', async () => {
    await publish('t-dup', '1');
    const res = await call('/admin/app/bundles', {
      method: 'PUT', headers: { ...auth, 'x-bundle-meta': meta({ channel: 't-dup', version: '1' }) }, body: zip('again'),
    });
    expect(res.status).toBe(409);
  });

  it('rolls back to the previous bundle and forces clients off the newer one', async () => {
    const a = await publish('t-roll', '1', { activate: true });
    const b = await publish('t-roll', '2', { activate: true });
    expect((await check('t-roll', a.id)).bundle?.id).toBe(b.id);
    const res = await post('/admin/app/channels/t-roll/rollback');
    expect(await res.json()).toMatchObject({ activeId: a.id, from: b.id });
    expect(await check('t-roll', b.id)).toMatchObject({ bundle: { id: a.id }, force: true });
    expect(await (await post('/admin/app/channels/t-roll/rollback')).json()).toMatchObject({ activeId: null });
    expect(await check('t-roll', a.id)).toMatchObject({ bundle: null, force: true });
    expect((await post('/admin/app/channels/t-roll/rollback')).status).toBe(409);
  });

  it('skips disabled and incompatible bundles', async () => {
    const a = await publish('t-skip', '1', { appVersion: '*' });
    const b = await publish('t-skip', '2');
    const c = await publish('t-skip', '3', { appVersion: '0.2.x', activate: true });
    expect((await check('t-skip', '', '0.2.1')).bundle?.id).toBe(c.id);
    expect((await check('t-skip', '', '0.1.4')).bundle?.id).toBe(b.id);
    const off = await call(`/admin/app/bundles/${b.id}`, { method: 'PATCH', headers: { ...auth, 'content-type': 'application/json' }, body: JSON.stringify({ enabled: false }) });
    expect(((await off.json()) as { bundle: Bundle }).bundle.enabled).toBe(false);
    expect((await check('t-skip', b.id, '0.1.4'))).toMatchObject({ bundle: { id: a.id }, force: true });
    expect((await call(`/v1/app/bundles/${b.id}/archive`)).status).toBe(404);
  });

  it('protects the active bundle from being disabled or deleted', async () => {
    const a = await publish('t-guard', '1', { activate: true });
    const patch = await call(`/admin/app/bundles/${a.id}`, { method: 'PATCH', headers: { ...auth, 'content-type': 'application/json' }, body: JSON.stringify({ enabled: false }) });
    expect(patch.status).toBe(409);
    expect((await call(`/admin/app/bundles/${a.id}`, { method: 'DELETE', headers: auth })).status).toBe(409);
    await post('/admin/app/channels/t-guard/active', { id: null });
    expect((await call(`/admin/app/bundles/${a.id}`, { method: 'DELETE', headers: auth })).status).toBe(200);
    const events = (await (await call('/admin/app/events?channel=t-guard', { headers: auth })).json()) as { events: { action: string }[] };
    expect(events.events.map((e) => e.action)).toEqual(['delete', 'builtin', 'activate', 'publish']);
  });

  it('marks a bundle as forced', async () => {
    const a = await publish('t-force', '1', { activate: true, force: true });
    expect(await check('t-force')).toMatchObject({ bundle: { id: a.id }, force: true });
  });

  it('serves the admin console page', async () => {
    const res = await call('/admin/console');
    expect(res.status).toBe(200);
    expect(await res.text()).toContain('Bản cập nhật giao diện');
  });
});
