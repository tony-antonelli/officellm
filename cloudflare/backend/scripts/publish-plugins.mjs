import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { request } from 'node:https';

const put = (url, body, headers) => new Promise((ok, fail) => {
  const req = request(url, { method: 'PUT', headers: { ...headers, 'content-length': body.length }, timeout: 0 }, (res) => {
    let text = '';
    res.setEncoding('utf8');
    res.on('data', (d) => { text += d; });
    res.on('end', () => ok({ status: res.statusCode ?? 0, body: text }));
  });
  req.on('error', fail);
  req.end(body);
});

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
  execFileSync('zip', ['-q', '-X', archive, ...files], { cwd: stage });
  const bytes = readFileSync(archive);
  rmSync(work, { recursive: true, force: true });
  return { bytes, files: files.length };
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
    if (platforms.length && !platforms.includes(b.platform)) continue;
    const meta = {
      title: info.title ?? manifest.title ?? id,
      summary: info.summary ?? manifest.description ?? '',
      description: manifest.description ?? '',
      version,
      tags: info.tags ?? [],
      languages: info.languages ?? ['vi', 'en'],
      author: info.author ?? manifest.author ?? config.author ?? '',
      files: b.files,
    };
    console.log(`${id} ${version} ${b.platform} ${b.files} files ${(b.bytes.length / 1024).toFixed(0)} KiB (${common.length} shared)`);
    if (dryRun) continue;
    const res = await retry(() => put(`${api}/admin/market/plugins/${id}?platform=${encodeURIComponent(b.platform)}`, b.bytes, {
      authorization: `Bearer ${token}`,
      'content-type': 'application/zip',
      'x-plugin-meta': encodeURIComponent(JSON.stringify(meta)),
    }), b.platform);
    if (res.status >= 300) throw new Error(`${id} ${b.platform}: ${res.status} ${res.body}`);
    console.log(`  uploaded ${b.platform}`);
  }
}
