import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const argv = process.argv.slice(2);
const flags = {};
const args = [];
for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (!a.startsWith('--')) { args.push(a); continue; }
  const [k, v] = a.slice(2).split('=');
  if (v !== undefined) flags[k] = v;
  else if (argv[i + 1] && !argv[i + 1].startsWith('--') && !['dry-run', 'no-latest', 'skip-existing'].includes(k)) flags[k] = argv[++i];
  else flags[k] = true;
}

const BUCKET = process.env.DOWNLOADS_BUCKET ?? 'officellm-downloads';
const ORIGIN = (process.env.DOWNLOADS_URL ?? 'https://download.officellm.vn').replace(/\/+$/, '');
const MANIFEST = 'version.json';
const backend = join(root, 'cloudflare/backend');
const conf = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
const product = conf.productName ?? 'OfficeLLM';
const dry = Boolean(flags['dry-run']);

const HELP = `OfficeLLM downloads: installers on ${ORIGIN}, listed in ${ORIGIN}/${MANIFEST}

  npm run downloads -- publish [--version x.y.z] [--targets mac,windows] [--notes "..."]
                               [--dir <folder>] [--require <key,...>] [--no-latest]
                               [--skip-existing] [--dry-run]
  npm run downloads -- latest <x.y.z>
  npm run downloads -- list
  npm run downloads -- check

  publish uploads the installers that "tauri build" left in src-tauri/target, or the ones in
  --dir, for the version (default: tauri.conf.json), records them in ${MANIFEST} and points
  "latest" at that version when it is the newest. The landing links (/dl/mac, /dl/windows)
  follow "latest" on their own.
  --require stops before uploading unless every listed platform (macos-aarch64, ...) is there.
  --skip-existing keeps the files the version already has.
  latest moves the pointer to a version that is already listed (rollback).
  check writes and removes a small file to prove that the credentials can upload.
  Bucket: ${BUCKET} (DOWNLOADS_BUCKET), public URL: ${ORIGIN} (DOWNLOADS_URL).`;

const fail = (msg) => { console.error(`\n✗ ${msg}`); process.exit(1); };

const wranglerBin = () => {
  const local = join(backend, 'node_modules/.bin', process.platform === 'win32' ? 'wrangler.cmd' : 'wrangler');
  return existsSync(local) ? [local, []] : [process.platform === 'win32' ? 'npx.cmd' : 'npx', ['wrangler']];
};

const wrangler = (list, { cwd = backend, capture = false, input } = {}) => {
  const [cmd, pre] = wranglerBin();
  if (!capture) console.log(`  wrangler ${list.join(' ')}`);
  if (dry && !capture) return { ok: true, out: '' };
  const r = spawnSync(cmd, [...pre, ...list], { cwd, input, encoding: capture ? 'utf8' : undefined, stdio: capture ? ['pipe', 'pipe', 'pipe'] : 'inherit', maxBuffer: 64 * 1024 * 1024 });
  return { ok: r.status === 0, out: capture ? r.stdout : '', err: capture ? r.stderr : '' };
};

const newer = (a, b) => {
  const x = a.split('.').map(Number);
  const y = b.split('.').map(Number);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};

const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

const readManifest = () => {
  const r = wrangler(['r2', 'object', 'get', `${BUCKET}/${MANIFEST}`, '--remote', '--pipe'], { capture: true });
  if (!r.ok && !/key does not exist|NoSuchKey/i.test(r.err)) return fail(`Reading ${MANIFEST} from ${BUCKET} failed:\n${r.err.trim()}`);
  if (!r.ok || !r.out.trim()) return { latest: null, updatedAt: null, versions: [] };
  try {
    const m = JSON.parse(r.out);
    return { latest: m.latest ?? null, updatedAt: m.updatedAt ?? null, versions: Array.isArray(m.versions) ? m.versions : [] };
  } catch {
    return fail(`${MANIFEST} in ${BUCKET} is not valid JSON; fix or delete it first.`);
  }
};

const writeManifest = (m) => {
  m.versions.sort((a, b) => (newer(a.version, b.version) ? -1 : newer(b.version, a.version) ? 1 : 0));
  m.updatedAt = new Date().toISOString();
  const file = join(mkdtempSync(join(tmpdir(), 'officellm-downloads-')), MANIFEST);
  writeFileSync(file, `${JSON.stringify(m, null, 2)}\n`);
  console.log(`\n▶ ${MANIFEST} · latest ${m.latest} · ${m.versions.length} version(s)`);
  const r = wrangler(['r2', 'object', 'put', `${BUCKET}/${MANIFEST}`, '--remote', '--file', file,
    '--content-type', 'application/json; charset=utf-8', '--cache-control', 'public, max-age=60']);
  if (!r.ok) fail(`Uploading ${MANIFEST} failed.`);
};

const MAC_ARCH = { aarch64: 'aarch64', x64: 'x86_64' };

const findArtifacts = (version, targets) => {
  const base = join(root, 'src-tauri/target');
  const flat = flags.dir ? resolve(String(flags.dir)) : null;
  const out = [];
  if (targets.includes('mac')) {
    for (const dir of ['release', 'aarch64-apple-darwin/release', 'x86_64-apple-darwin/release']) {
      for (const [arch, key] of Object.entries(MAC_ARCH)) {
        const file = join(flat ?? join(base, dir, 'bundle/dmg'), `${product}_${version}_${arch}.dmg`);
        if (existsSync(file) && !out.some((a) => a.key === `macos-${key}`)) {
          out.push({ key: `macos-${key}`, file, type: 'application/x-apple-diskimage' });
        }
      }
    }
  }
  if (targets.includes('windows')) {
    for (const dir of ['x86_64-pc-windows-msvc/release', 'release']) {
      const file = join(flat ?? join(base, dir, 'bundle/nsis'), `${product}_${version}_x64-setup.exe`);
      if (existsSync(file) && !out.some((a) => a.key === 'windows-x86_64')) {
        out.push({ key: 'windows-x86_64', file, type: 'application/vnd.microsoft.portable-executable' });
      }
    }
  }
  return out;
};

const command = args[0] ?? 'help';

if (command === 'publish') {
  const version = String(flags.version ?? conf.version);
  if (!/^\d+\.\d+\.\d+$/.test(version)) fail(`Bad version "${version}".`);
  const targets = String(flags.targets ?? 'mac,windows').split(',').map((t) => t.trim());
  const list = findArtifacts(version, targets);
  if (!list.length) fail(`No installers for ${version} in ${flags.dir ?? 'src-tauri/target'} (${targets.join(', ')}). Build first.`);
  const missing = String(flags.require ?? '').split(',').filter((k) => k && !list.some((x) => x.key === k));
  if (missing.length) fail(`No installer for ${version}: ${missing.join(', ')}.`);
  const m = readManifest();
  const entry = m.versions.find((v) => v.version === version) ?? { version, date: null, notes: '', files: {} };
  for (const a of list) {
    if (flags['skip-existing'] && entry.files[a.key]) { console.log(`  ${a.key} is already on the server`); continue; }
    const name = basename(a.file);
    const size = statSync(a.file).size;
    console.log(`\n▶ ${a.key} · ${name} · ${(size / 1048576).toFixed(1)} MB`);
    const r = wrangler(['r2', 'object', 'put', `${BUCKET}/${name}`, '--remote', '--file', a.file,
      '--content-type', a.type, '--content-disposition', `attachment; filename="${name}"`,
      '--cache-control', 'public, max-age=31536000, immutable']);
    if (!r.ok) fail(`Uploading ${name} failed.`);
    entry.files[a.key] = { name, url: `${ORIGIN}/${name}`, size, sha256: dry ? '' : sha256(a.file) };
  }
  entry.date = new Date().toISOString();
  if (flags.notes !== undefined) entry.notes = String(flags.notes);
  if (!m.versions.includes(entry)) m.versions.push(entry);
  if (!flags['no-latest'] && (!m.latest || !newer(m.latest, version))) m.latest = version;
  if (!dry) writeManifest(m);
  console.log(`\n✓ ${version} on ${ORIGIN} · latest ${m.latest}`);
} else if (command === 'latest') {
  const version = args[1];
  const m = readManifest();
  if (!m.versions.some((v) => v.version === version)) fail(`${version ?? '(none)'} is not in ${MANIFEST}: ${m.versions.map((v) => v.version).join(', ') || 'empty'}.`);
  m.latest = version;
  if (!dry) writeManifest(m);
  console.log(`\n✓ latest is now ${version}`);
} else if (command === 'check') {
  const m = readManifest();
  const probe = `${BUCKET}/check-${Date.now()}.txt`;
  const put = wrangler(['r2', 'object', 'put', probe, '--remote', '--pipe', '--content-type', 'text/plain'], { capture: true, input: 'ok' });
  if (!put.ok) fail(`These credentials cannot write to ${BUCKET}:\n${put.err.trim()}`);
  if (!wrangler(['r2', 'object', 'delete', probe, '--remote'], { capture: true }).ok) fail(`Could not remove ${probe}.`);
  console.log(`✓ can read and write ${BUCKET} · latest ${m.latest}`);
} else if (command === 'list') {
  const m = readManifest();
  console.log(`latest ${m.latest ?? '-'} · updated ${m.updatedAt ?? '-'}`);
  for (const v of m.versions) {
    console.log(`  ${v.version === m.latest ? '*' : ' '} ${v.version.padEnd(10)} ${(v.date ?? '').slice(0, 16)}  ${Object.keys(v.files ?? {}).join(', ')}  ${v.notes ?? ''}`);
  }
} else {
  console.log(HELP);
}
