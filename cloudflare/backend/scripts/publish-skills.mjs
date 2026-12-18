import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const configPath = resolve(process.argv.find((a) => a.startsWith('--config='))?.slice(9) ?? join(here, '../../../content/cloudflare/backend/scripts/market-skills.json'));
const content = dirname(configPath);
const config = JSON.parse(readFileSync(configPath, 'utf8'));
const source = resolve(content, config.source);
const api = (process.env.MARKET_API ?? process.argv[2] ?? '').replace(/\/$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const dryRun = process.argv.includes('--dry-run');
const only = process.argv.filter((a) => a.startsWith('--only=')).map((a) => a.slice(7));

if (!dryRun && (!api || !token)) {
  console.error('usage: MARKET_API=<url> ADMIN_TOKEN=<token> node scripts/publish-skills.mjs [--config=<file>] [--dry-run] [--only=<id>]');
  process.exit(1);
}

const SKIP = new Set(['.DS_Store', '__pycache__', 'node_modules', '.git']);

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  if (SKIP.has(name)) return [];
  const p = join(dir, name);
  return statSync(p).isDirectory() ? walk(p) : [p];
});

const frontmatter = (text) => {
  const m = text.match(/^---\n([\s\S]*?)\n---/);
  const out = {};
  for (const line of (m?.[1] ?? '').split('\n')) {
    const kv = line.match(/^([a-zA-Z_-]+):\s*(.*)$/);
    if (kv) out[kv[1]] = kv[2].replace(/^["']|["']$/g, '');
  }
  return out;
};

for (const [id, info] of Object.entries(config.skills)) {
  if (only.length && !only.includes(id)) continue;
  const dir = join(source, id);
  const files = walk(dir).map((f) => relative(dir, f)).sort();
  if (!files.includes('SKILL.md')) throw new Error(`${id}: missing SKILL.md`);
  const fm = frontmatter(readFileSync(join(dir, 'SKILL.md'), 'utf8'));
  if (fm.name && fm.name !== id) throw new Error(`${id}: SKILL.md name is ${fm.name}`);

  const hash = createHash('sha256');
  for (const f of files) hash.update(f).update('\0').update(readFileSync(join(dir, f)));
  const version = `${info.version ?? '1.0.0'}-${hash.digest('hex').slice(0, 8)}`;

  const work = mkdtempSync(join(tmpdir(), 'officellm-skill-'));
  const archive = join(work, `${id}.zip`);
  execFileSync('zip', ['-q', '-X', archive, ...files], { cwd: dir });
  const bytes = readFileSync(archive);
  rmSync(work, { recursive: true, force: true });

  const meta = {
    title: info.title,
    summary: info.summary,
    description: fm.description ?? '',
    version,
    tags: info.tags ?? [],
    docTypes: info.docTypes ?? [],
    languages: info.languages ?? ['vi', 'en'],
    locales: info.locales ?? {},
    author: info.author ?? config.author ?? '',
    files: files.length,
  };
  console.log(`${id} ${version} ${files.length} files ${(bytes.length / 1024).toFixed(0)} KiB`);
  if (dryRun) continue;

  const res = await fetch(`${api}/admin/market/skills/${id}`, {
    method: 'PUT',
    headers: {
      authorization: `Bearer ${token}`,
      'content-type': 'application/zip',
      'x-skill-meta': encodeURIComponent(JSON.stringify(meta)),
    },
    body: bytes,
  });
  if (!res.ok) throw new Error(`${id}: ${res.status} ${await res.text()}`);
}
