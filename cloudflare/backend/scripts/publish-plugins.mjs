import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { closeSync, cpSync, existsSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { request } from 'node:https';

const send = (method, url, body, headers) => new Promise((ok, fail) => {
  const req = request(url, { method, headers: { ...headers, 'content-length': body.length }, timeout: 0 }, (res) => {
    let text = '';
    res.setEncoding('utf8');
    res.on('data', (d) => { text += d; });
    res.on('end', () => ok({ status: res.statusCode ?? 0, body: text }));
  });
  req.on('error', fail);
  req.end(body);
});

const put = (url, body, headers) => send('PUT', url, body, headers);

const retry = async (send, label, tries = 4) => {
  for (let i = 1; ; i++) {
    const started = Date.now();
    try {
      const res = await send();
      if (res.status < 500 || i >= tries) return res;
      console.log(`  ${label}: ${res.status}, retrying (${i}/${tries})`);
    } catch (e) {
      if (i >= tries) throw e;
      console.log(`  ${label}: ${e.code ?? e.message} after ${Math.round((Date.now() - started) / 1000)}s, retrying (${i}/${tries})`);
    }
    await new Promise((r) => setTimeout(r, 5000 * i));
  }
};

const here = dirname(fileURLToPath(import.meta.url));
const content = resolve(here, '../../../content/cloudflare/backend/scripts');
const config = JSON.parse(readFileSync(join(content, 'market-plugins.json'), 'utf8'));
const source = resolve(content, config.source);
const api = (process.env.MARKET_API ?? process.argv[2] ?? '').replace(/\/$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const dryRun = process.argv.includes('--dry-run');
const only = process.argv.filter((a) => a.startsWith('--only=')).map((a) => a.slice(7));
const platforms = process.argv.filter((a) => a.startsWith('--platform=')).map((a) => a.slice(11));

if (!dryRun && (!api || !token)) {
  console.error('usage: MARKET_API=<url> ADMIN_TOKEN=<token> node scripts/publish-plugins.mjs [--dry-run] [--only=<id>]');
  process.exit(1);
}

const SKIP = new Set(['.DS_Store', '__pycache__', 'node_modules', '.git', '.officellm-plugin.json']);
const PLATFORMS = 'platforms';

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  if (SKIP.has(name)) return [];
  const p = join(dir, name);
  return statSync(p).isDirectory() ? walk(p) : [p];
});

const digest = (dir, files) => {
  const hash = createHash('sha256');
  for (const f of files) hash.update(f).update('\0').update(readFileSync(join(dir, f)));
  return hash.digest('hex').slice(0, 8);
};

const pack = (dirs, id) => {
  const work = mkdtempSync(join(tmpdir(), 'officellm-plugin-'));
  const stage = join(work, id);
  const [root] = dirs;
  for (const d of dirs) cpSync(d, stage, { recursive: true, filter: (p) => !SKIP.has(p.split(/[\\/]/).pop()) && p !== join(root, PLATFORMS) });
  const files = walk(stage).map((f) => relative(stage, f)).sort();
  const archive = join(work, `${id}.zip`);
  execFileSync('zip', ['-q', '-X', '-@', archive], { cwd: stage, input: files.join('\n'), maxBuffer: 1 << 30 });
  rmSync(stage, { recursive: true, force: true });
  return { archive, size: statSync(archive).size, files: files.length, done: () => rmSync(work, { recursive: true, force: true }) };
};

const PART = 90 * 1024 * 1024;

const fileSha256 = (file) => {
  const hash = createHash('sha256');
  const fd = openSync(file, 'r');
  const buf = Buffer.alloc(16 * 1024 * 1024);
  for (let n; (n = readSync(fd, buf, 0, buf.length, null)) > 0;) hash.update(buf.subarray(0, n));
  closeSync(fd);
  return hash.digest('hex');
};

const ok = (res, label) => {
  if (res.status >= 300) throw new Error(`${label}: ${res.status} ${res.body}`);
  return JSON.parse(res.body || '{}');
};

const uploadParts = async (id, b, meta) => {
  const q = `?platform=${encodeURIComponent(b.platform)}&version=${encodeURIComponent(meta.version)}`;
  const auth = { authorization: `Bearer ${token}` };
  const base = `${api}/admin/market/plugins/${id}/uploads`;
  const { uploadId } = ok(await retry(() => send('POST', `${base}${q}`, Buffer.alloc(0), auth), 'start'), 'start');
  const fd = openSync(b.archive, 'r');
  const parts = [];
  try {
    const count = Math.ceil(b.size / PART);
    for (let n = 1; n <= count; n++) {
      const len = Math.min(PART, b.size - (n - 1) * PART);
      const chunk = Buffer.alloc(len);
      readSync(fd, chunk, 0, len, (n - 1) * PART);
      parts.push(ok(await retry(() => put(`${base}/${uploadId}/${n}${q}`, chunk, { ...auth, 'content-type': 'application/octet-stream' }), `part ${n}`), `part ${n}`));
      console.log(`  part ${n}/${count}`);
    }
  } catch (e) {
    await send('DELETE', `${base}/${uploadId}${q}`, Buffer.alloc(0), auth).catch(() => {});
    throw e;
  } finally {
    closeSync(fd);
  }
  const body = Buffer.from(JSON.stringify({ parts, sha256: fileSha256(b.archive) }));
  return retry(() => send('POST', `${base}/${uploadId}/complete${q}`, body, {
    ...auth,
    'content-type': 'application/json',
    'x-plugin-meta': encodeURIComponent(JSON.stringify(meta)),
  }), 'complete');
};

for (const [id, info] of Object.entries(config.plugins)) {
  if (only.length && !only.includes(id)) continue;
  const dir = join(source, id);
  const manifest = JSON.parse(readFileSync(join(dir, 'plugin.json'), 'utf8'));
  if (manifest.name !== id) throw new Error(`${id}: plugin.json name is ${manifest.name}`);
  const common = walk(dir).map((f) => relative(dir, f)).filter((f) => !f.startsWith(`${PLATFORMS}/`) && !f.startsWith(`${PLATFORMS}\\`)).sort();
  const overlays = existsSync(join(dir, PLATFORMS)) ? readdirSync(join(dir, PLATFORMS)).filter((p) => !SKIP.has(p)) : [];
  const version = `${manifest.version ?? '1.0.0'}-${digest(dir, walk(dir).map((f) => relative(dir, f)).sort())}`;

  const builds = overlays.length
    ? overlays.map((platform) => ({ platform, ...pack([dir, join(dir, PLATFORMS, platform)], id) }))
    : [{ platform: 'any', ...pack([dir], id) }];

  for (const b of builds) {
    if (platforms.length && !platforms.includes(b.platform)) { b.done(); continue; }
    const meta = {
      title: info.title ?? manifest.title ?? id,
      summary: info.summary ?? manifest.description ?? '',
      description: manifest.description ?? '',
      version,
      tags: info.tags ?? [],
      languages: info.languages ?? ['vi', 'en'],
      locales: info.locales ?? {},
      author: info.author ?? manifest.author ?? config.author ?? '',
      files: b.files,
    };
    console.log(`${id} ${version} ${b.platform} ${b.files} files ${(b.size / 1024).toFixed(0)} KiB (${common.length} shared)`);
    if (dryRun) { b.done(); continue; }
    const res = b.size > PART
      ? await uploadParts(id, b, meta)
      : await retry(() => put(`${api}/admin/market/plugins/${id}?platform=${encodeURIComponent(b.platform)}`, readFileSync(b.archive), {
        authorization: `Bearer ${token}`,
        'content-type': 'application/zip',
        'x-plugin-meta': encodeURIComponent(JSON.stringify(meta)),
      }), b.platform);
    b.done();
    if (res.status >= 300) throw new Error(`${id} ${b.platform}: ${res.status} ${res.body}`);
    console.log(`  uploaded ${b.platform}`);
  }
}
