import { env } from 'cloudflare:test';
import { describe, expect, it } from 'vitest';
import app from '../src/index';
import { parseTemplateMeta } from '../src/routes/catalog';

const BASE = 'https://api.test';
const ADMIN = 'admin-test-token';
const call = (path: string, init?: RequestInit) => app.request(`${BASE}${path}`, init, env);
const zip = (extra = '') => new Uint8Array([0x50, 0x4b, 0x03, 0x04, ...new TextEncoder().encode(`tpl${extra}`)]);
const tmeta = (over: Record<string, unknown> = {}) =>
  encodeURIComponent(JSON.stringify({ title: 'Đồ án PTIT', summary: 'Theo QĐ 4228', kind: 'docs', docTypes: ['thesis'], main: 'main.tex', version: '1.0.0', files: 4, ...over }));
const auth = { authorization: `Bearer ${ADMIN}` };

type Catalog = { docTypes: { id: string; kind: string; label: { vi: string; en: string } }[]; templates: { id: string; title: string; summary: string; docTypes: string[]; kind: string; version: string; sha256: string }[] };

describe('catalog', () => {
  it('serves the seeded document types', async () => {
    const res = await call('/v1/market/catalog');
    expect(res.status).toBe(200);
    const body = (await res.json()) as Catalog;
    expect(body.docTypes.map((d) => d.id)).toEqual(['thesis', 'report', 'paper', 'essay', 'exam', 'defense', 'talk']);
    expect(body.docTypes[0]).toMatchObject({ kind: 'docs', label: { vi: 'Đồ án, khoá luận', en: 'Thesis' } });
    expect(body.docTypes.find((d) => d.id === 'exam')).toMatchObject({ kind: 'docs', label: { vi: 'Đề kiểm tra, đề thi', en: 'Tests and exams' } });
    expect(body.templates).toEqual([]);
  });

  it('publishes templates with document types and serves their archives', async () => {
    const put = (id: string, body: Uint8Array, m = tmeta(), headers: Record<string, string> = auth) =>
      call(`/admin/market/templates/${id}`, { method: 'PUT', headers: { ...headers, 'x-template-meta': m, 'content-type': 'application/zip' }, body });
    expect((await put('do-an-ptit', zip(), tmeta(), {})).status).toBe(401);
    expect((await put('do-an-ptit', zip(), tmeta({ kind: 'sheets' }))).status).toBe(400);
    expect((await put('do-an-ptit', zip(), tmeta({ main: '../x.tex' }))).status).toBe(400);
    expect((await put('do-an-ptit', zip('-1'))).status).toBe(200);
    expect((await put('trinh-chieu', zip(), tmeta({ title: 'Trình chiếu', kind: 'slides', docTypes: ['defense', 'talk', 'Bad Tag'], main: 'deck.json', position: 5 }))).status).toBe(200);
    expect((await put('reels-co-ban', zip(), tmeta({ title: 'Reels', kind: 'reels', docTypes: ['short'], main: 'reel.json', position: 9 }))).status).toBe(200);

    const body = (await (await call('/v1/market/catalog')).json()) as Catalog;
    expect(body.templates.map((t) => t.id)).toEqual(['do-an-ptit', 'trinh-chieu', 'reels-co-ban']);
    expect(body.templates[2].kind).toBe('reels');
    expect(body.templates[1].docTypes).toEqual(['defense', 'talk']);

    const archive = await call('/v1/market/templates/do-an-ptit/archive');
    expect(archive.headers.get('x-template-version')).toBe('1.0.0');
    expect(archive.headers.get('x-template-sha256')).toBe(body.templates[0].sha256);
    expect(new Uint8Array(await archive.arrayBuffer())).toEqual(zip('-1'));

    expect((await put('do-an-ptit', zip('-2'), tmeta({ version: '1.1.0' }))).status).toBe(200);
    expect(await env.BUCKET.head('market/templates/do-an-ptit/1.0.0.zip')).toBeNull();
    expect((await call('/admin/market/templates/do-an-ptit', { method: 'DELETE', headers: auth })).status).toBe(200);
    expect((await call('/v1/market/templates/do-an-ptit/archive')).status).toBe(404);
  });

  it('keeps the skills a template installs, set at publish time or by an admin', async () => {
    const put = (m: string) =>
      call('/admin/market/templates/sk', { method: 'PUT', headers: { ...auth, 'x-template-meta': m, 'content-type': 'application/zip' }, body: zip() });
    const skillsOf = async () => ((await (await call('/v1/market/catalog')).json()) as { templates: { id: string; skills: string[] }[] }).templates.find((t) => t.id === 'sk')!.skills;
    expect((await put(tmeta({ skills: ['academic-prose', 'Bad Id', 'academic-prose'] }))).status).toBe(200);
    expect(await skillsOf()).toEqual(['academic-prose']);
    expect((await put(tmeta({ version: '1.1.0' }))).status).toBe(200);
    expect(await skillsOf()).toEqual(['academic-prose']);
    const set = (body: unknown, headers: Record<string, string> = auth) =>
      call('/admin/market/templates/sk/skills', { method: 'PUT', headers: { ...headers, 'content-type': 'application/json' }, body: JSON.stringify(body) });
    expect((await set({ skills: [] }, {})).status).toBe(401);
    expect((await set({ skills: 'x' })).status).toBe(400);
    expect((await set({ skills: ['ptit-do-an', 'academic-prose'] })).status).toBe(200);
    expect(await skillsOf()).toEqual(['ptit-do-an', 'academic-prose']);
    expect((await call('/admin/market/templates/none/skills', { method: 'PUT', headers: { ...auth, 'content-type': 'application/json' }, body: JSON.stringify({ skills: [] }) })).status).toBe(404);
    expect((await put(tmeta({ version: '1.2.0', skills: [] }))).status).toBe(200);
    expect(await skillsOf()).toEqual([]);
  });

  it('stores a preview in R2 next to the archive and drops it with the version', async () => {
    const meta = (version: string) => encodeURIComponent(JSON.stringify({ title: 'Trình chiếu', summary: 'S', kind: 'slides', main: 'deck.json', version }));
    const put = (version: string) => call('/admin/market/templates/tc', { method: 'PUT', headers: { ...auth, 'x-template-meta': meta(version) }, body: zip(version) });
    const preview = (body: unknown, headers: Record<string, string> = auth) =>
      call('/admin/market/templates/tc/preview', { method: 'PUT', headers: { ...headers, 'content-type': 'application/json' }, body: JSON.stringify(body) });

    expect((await preview({ theme: '', slides: ['<section></section>'] })).status).toBe(404);
    await put('1.0.0');
    expect((await call('/v1/market/templates/tc/preview')).status).toBe(404);
    expect((await preview({ theme: 'x', slides: ['<a>'] }, {})).status).toBe(401);
    expect((await preview({ theme: 'x', slides: [] })).status).toBe(400);
    expect((await preview({ theme: 'x', slides: Array(9).fill('<a>') })).status).toBe(400);
    expect((await preview({ theme: '.slide{}', slides: ['<section class="slide">A</section>', '<section class="slide">B</section>'] })).status).toBe(200);

    const res = await call('/v1/market/templates/tc/preview');
    expect(res.status).toBe(200);
    expect(res.headers.get('x-template-version')).toBe('1.0.0');
    expect(await res.json()).toEqual({ theme: '.slide{}', slides: ['<section class="slide">A</section>', '<section class="slide">B</section>'] });
    expect(await env.BUCKET.head('market/templates/tc/1.0.0-preview.json')).not.toBeNull();

    await put('1.1.0');
    expect(await env.BUCKET.head('market/templates/tc/1.0.0-preview.json')).toBeNull();
    expect((await call('/v1/market/templates/tc/preview')).status).toBe(404);
    await preview({ theme: '', slides: ['<a>'] });
    expect((await call('/admin/market/templates/tc', { method: 'DELETE', headers: auth })).status).toBe(200);
    expect(await env.BUCKET.head('market/templates/tc/1.1.0-preview.json')).toBeNull();
  });

  it('serves a language picked by header and keeps requests without it on the Vietnamese base', async () => {
    const put = (id: string, body: Uint8Array, m: string, extra: Record<string, string> = {}) =>
      call(`/admin/market/templates/${id}`, { method: 'PUT', headers: { ...auth, ...extra, 'x-template-meta': m, 'content-type': 'application/zip' }, body });
    const en = { 'x-officellm-lang': 'en' };
    expect((await put('bc', zip('vi'), tmeta({ title: 'Báo cáo chung', summary: 'Báo cáo gọn', version: '1.0.0-aa' }))).status).toBe(200);
    expect((await put('ptit', zip('ptit'), tmeta({ title: 'Đồ án PTIT', version: '1.0.0-bb', languages: ['vi'] }))).status).toBe(200);
    expect((await put('ghost', zip('x'), tmeta({ title: 'General report', summary: 'S', version: '1.0.0-cc' }), { 'x-template-lang': 'en' })).status).toBe(404);
    expect((await put('bc', zip('x'), tmeta({ version: '1.0.0-cc' }), { 'x-template-lang': 'vi' })).status).toBe(400);
    expect((await put('bc', zip('en'), tmeta({ title: 'General report', summary: 'A compact report', version: '1.0.0-dd' }), { 'x-template-lang': 'en' })).status).toBe(200);

    const plain = (await (await call('/v1/market/catalog')).json()) as Catalog;
    expect(plain.templates.filter((t) => ['bc', 'ptit'].includes(t.id)).map((t) => [t.id, t.title, t.version])).toEqual([['bc', 'Báo cáo chung', '1.0.0-aa'], ['ptit', 'Đồ án PTIT', '1.0.0-bb']]);
    const english = (await (await call('/v1/market/catalog', { headers: en })).json()) as Catalog;
    expect(english.templates.filter((t) => ['bc', 'ptit'].includes(t.id)).map((t) => [t.id, t.title, t.summary, t.version])).toEqual([['bc', 'General report', 'A compact report', '1.0.0-dd']]);
    const french = (await (await call('/v1/market/catalog', { headers: { 'x-officellm-lang': 'fr' } })).json()) as Catalog;
    expect(french.templates.filter((t) => ['bc', 'ptit'].includes(t.id)).map((t) => t.title)).toEqual(['Báo cáo chung']);

    expect(new Uint8Array(await (await call('/v1/market/templates/bc/archive')).arrayBuffer())).toEqual(zip('vi'));
    const enArchive = await call('/v1/market/templates/bc/archive', { headers: en });
    expect(enArchive.headers.get('x-template-version')).toBe('1.0.0-dd');
    expect(enArchive.headers.get('x-template-sha256')).toBe(english.templates.find((t) => t.id === 'bc')!.sha256);
    expect(new Uint8Array(await enArchive.arrayBuffer())).toEqual(zip('en'));

    const preview = (body: unknown, extra: Record<string, string> = {}) =>
      call('/admin/market/templates/bc/preview', { method: 'PUT', headers: { ...auth, ...extra, 'content-type': 'application/json' }, body: JSON.stringify(body) });
    expect((await preview({ theme: '', slides: ['<p>Xin chào</p>'] })).status).toBe(200);
    expect((await preview({ theme: '', slides: ['<p>Hello</p>'] }, { 'x-template-lang': 'en' })).status).toBe(200);
    expect(await (await call('/v1/market/templates/bc/preview')).json()).toEqual({ theme: '', slides: ['<p>Xin chào</p>'] });
    expect(await (await call('/v1/market/templates/bc/preview', { headers: en })).json()).toEqual({ theme: '', slides: ['<p>Hello</p>'] });

    expect((await call('/admin/market/templates/bc', { method: 'DELETE', headers: auth })).status).toBe(200);
    expect(await env.BUCKET.head('market/templates/bc/1.0.0-dd.en.zip')).toBeNull();
    expect((await call('/v1/market/templates/bc/archive', { headers: en })).status).toBe(404);
    await call('/admin/market/templates/ptit', { method: 'DELETE', headers: auth });
  });

  it('replaces document types', async () => {
    const put = (docTypes: unknown) => call('/admin/market/doc-types', { method: 'PUT', headers: { ...auth, 'content-type': 'application/json' }, body: JSON.stringify({ docTypes }) });
    expect((await put([{ id: 'x', kind: 'sheets', label: { vi: 'a', en: 'a' } }])).status).toBe(400);
    const ok = await put([{ id: 'cv', kind: 'docs', label: { vi: 'CV', en: 'Résumé' } }, { id: 'thesis', kind: 'docs', label: { vi: 'Đồ án', en: 'Thesis' } }]);
    expect(ok.status).toBe(200);
    const body = (await (await call('/v1/market/catalog')).json()) as Catalog;
    expect(body.docTypes.map((d) => d.id)).toEqual(['cv', 'thesis']);
  });

  it('filters skills by document type', async () => {
    const meta = (docTypes: string[]) => encodeURIComponent(JSON.stringify({ title: 'T', summary: 'S', version: '1.0.0', docTypes }));
    const put = (id: string, docTypes: string[]) =>
      call(`/admin/market/skills/${id}`, { method: 'PUT', headers: { ...auth, 'x-skill-meta': meta(docTypes) }, body: zip(id) });
    await put('thesis-only', ['thesis']);
    await put('slides-only', ['defense', 'talk']);
    await put('anywhere', []);
    const ids = async (q: string) => ((await (await call(`/v1/market/skills${q}`)).json()) as { skills: { id: string; docTypes: string[] }[] }).skills.map((s) => s.id).sort();
    expect(await ids('')).toEqual(['anywhere', 'slides-only', 'thesis-only']);
    expect(await ids('?docType=thesis')).toEqual(['anywhere', 'thesis-only']);
    expect(await ids('?docType=talk')).toEqual(['anywhere', 'slides-only']);
  });

  it('filters skills by language', async () => {
    const meta = (languages?: unknown) => encodeURIComponent(JSON.stringify({ title: 'T', summary: 'S', version: '1.0.0', languages }));
    const put = (id: string, languages?: unknown) =>
      call(`/admin/market/skills/${id}`, { method: 'PUT', headers: { ...auth, 'x-skill-meta': meta(languages) }, body: zip(id) });
    await put('vi-only', ['vi', 'VI', 'vie']);
    await put('both', ['vi', 'en']);
    await put('any');
    const list = async (q: string) => ((await (await call(`/v1/market/skills${q}`)).json()) as { skills: { id: string; languages: string[] }[] }).skills;
    const mine = ['vi-only', 'both', 'any'];
    const ids = async (q: string) => (await list(q)).map((s) => s.id).filter((id) => mine.includes(id)).sort();
    expect(await ids('?lang=en')).toEqual(['any', 'both']);
    expect(await ids('?lang=vi')).toEqual(['any', 'both', 'vi-only']);
    expect((await list('')).find((s) => s.id === 'vi-only')!.languages).toEqual(['vi']);
  });

  it('bounds template metadata', () => {
    expect(parseTemplateMeta(undefined)).toBeNull();
    expect(parseTemplateMeta(tmeta({ version: '' }))).toBeNull();
    expect(parseTemplateMeta(tmeta({ docTypes: ['ok', 'Not OK', 'ok'] }))!.docTypes).toEqual(['ok']);
  });
});
