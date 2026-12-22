import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import worker from '../cloudflare/landing/worker.js';

const file = (name: string) => ({ url: `https://download.officellm.vn/${name}` });
const manifest = {
  latest: '0.2.0',
  versions: [
    { version: '0.3.0', files: { 'macos-aarch64': file('new.dmg') } },
    { version: '0.2.0', files: { 'macos-aarch64': file('mac.dmg') } },
    { version: '0.1.0', files: { 'macos-aarch64': file('old.dmg'), 'windows-x86_64': file('win.exe') } },
  ],
};
const go = async (path: string, stored: unknown) => {
  const env = {
    DOWNLOADS: { get: async () => { if (stored instanceof Error) throw stored; return stored && { json: async () => stored }; } },
    ASSETS: { fetch: async () => new Response('page') },
  };
  const r = await worker.fetch(new Request(`https://officellm.vn${path}`), env);
  return [r.status, r.headers.get('location')];
};
const github = 'https://github.com/tony-antonelli/officellm/releases/latest';

test('fixed links lead to the latest installer that has the platform', async () => {
  assert.deepEqual(await go('/dl/mac', manifest), [302, 'https://download.officellm.vn/mac.dmg']);
  assert.deepEqual(await go('/dl/windows', manifest), [302, 'https://download.officellm.vn/win.exe']);
});

test('fixed links fall back to GitHub when there is nothing to serve', async () => {
  assert.deepEqual(await go('/dl/mac-intel', manifest), [302, github]);
  assert.deepEqual(await go('/dl/mac', null), [302, github]);
  assert.deepEqual(await go('/dl/mac', new Error('down')), [302, github]);
  assert.deepEqual(await go('/dl/mac', { latest: '1', versions: [{ version: '1', files: { 'macos-aarch64': { url: 'https://evil.test/x' } } }] }), [302, github]);
});

test('other paths stay on the site', async () => {
  assert.deepEqual(await go('/dl/toString', manifest), [200, null]);
  assert.deepEqual(await go('/download', manifest), [200, null]);
});

test('landing pages carry no version of their own', () => {
  for (const page of ['index', 'en', 'download']) {
    const html = readFileSync(new URL(`../cloudflare/landing/${page}.html`, import.meta.url), 'utf8');
    assert.doesNotMatch(html, /OfficeLLM_\d|<b data-ver>v?\d|"softwareVersion"/, page);
  }
});
