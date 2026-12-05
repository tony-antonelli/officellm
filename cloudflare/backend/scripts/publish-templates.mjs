import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const config = JSON.parse(readFileSync(join(here, 'market-templates.json'), 'utf8'));
const source = resolve(here, config.source);
const api = (process.env.MARKET_API ?? process.argv[2] ?? '').replace(/\/$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const dryRun = process.argv.includes('--dry-run');
const only = process.argv.filter((a) => a.startsWith('--only=')).map((a) => a.slice(7));

if (!dryRun && (!api || !token)) {
  console.error('usage: MARKET_API=<url> ADMIN_TOKEN=<token> node scripts/publish-templates.mjs [--dry-run] [--only=<id>]');
  process.exit(1);
}

const SKIP = new Set(['.DS_Store', '__pycache__', 'node_modules', '.git']);

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  if (SKIP.has(name)) return [];
  const p = join(dir, name);
  return statSync(p).isDirectory() ? walk(p) : [p];
});

for (const [id, info] of Object.entries(config.templates)) {
  if (only.length && !only.includes(id)) continue;
  const dir = join(source, id);
  const spec = JSON.parse(readFileSync(join(dir, 'template.json'), 'utf8'));
  const files = walk(dir).map((f) => relative(dir, f)).sort();

  const hash = createHash('sha256');
  for (const f of files) hash.update(f).update('\0').update(readFileSync(join(dir, f)));
  const version = `${info.version ?? '1.0.0'}-${hash.digest('hex').slice(0, 8)}`;

  const work = mkdtempSync(join(tmpdir(), 'officellm-template-'));
  const archive = join(work, `${id}.zip`);
  execFileSync('zip', ['-q', '-X', archive, ...files], { cwd: dir });
  const bytes = readFileSync(archive);
  rmSync(work, { recursive: true, force: true });

  const meta = {
    title: info.title ?? spec.name,
    summary: info.summary ?? spec.description,
    kind: spec.kind,
    docTypes: info.docTypes ?? spec.docTypes ?? [],
    main: spec.main,
    version,
    author: info.author ?? config.author ?? '',
    files: files.length,
    position: info.position ?? 0,
  };
  console.log(`${id} ${version} ${meta.kind} [${meta.docTypes.join(', ')}] ${files.length} files ${(bytes.length / 1024).toFixed(0)} KiB`);
  if (dryRun) continue;

  const res = await fetch(`${api}/admin/market/templates/${id}`, {
    method: 'PUT',
    headers: {
      authorization: `Bearer ${token}`,
      'content-type': 'application/zip',
      'x-template-meta': encodeURIComponent(JSON.stringify(meta)),
    },
    body: bytes,
  });
  if (!res.ok) throw new Error(`${id}: ${res.status} ${await res.text()}`);
}
