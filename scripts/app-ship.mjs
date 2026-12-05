import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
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
  else if (argv[i + 1] && !argv[i + 1].startsWith('--') && !['dry-run', 'no-publish', 'keep-version', 'no-downloads', 'no-deploy'].includes(k)) flags[k] = argv[++i];
  else flags[k] = true;
}

const HELP = `OfficeLLM ship: bump the version, build the installers and publish the self-update

  npm run app:ship:stg -- [patch|minor|major|x.y.z] [--notes "..."] [--targets mac,windows]
                          [--channel stable] [--no-publish] [--keep-version] [--dry-run]
  npm run app:ship:prod -- ... [--no-downloads] [--no-deploy]

  patch is the default. On macOS the default targets are mac and windows (cross-built with
  cargo-xwin); elsewhere only the host. If a build fails, the version goes back to what it was.
  ADMIN_TOKEN comes from the environment or cloudflare/backend/.env.
  On prod the installers also go to the downloads bucket and version.json, and the landing
  is updated and deployed (scripts/downloads.mjs); --no-downloads skips that, --no-deploy
  keeps the landing local.`;

if (flags.help || args[0] === 'help') { console.log(HELP); process.exit(0); }

const ENVS = {
  stg: { api: 'OFFICELLM_API_STAGING', wrangler: 'staging', build: 'app:build:stg', release: 'app:release:stg' },
  prod: { api: 'OFFICELLM_API_PRODUCTION', wrangler: 'production', build: 'app:build:prod', release: 'app:release:prod' },
};
const env = ENVS[flags.env ?? 'stg'];
const fail = (msg) => { console.error(`\n✗ ${msg}`); process.exit(1); };
if (!env) fail(`--env must be one of ${Object.keys(ENVS).join(', ')}`);

const loadDotenv = (file) => {
  if (!existsSync(file)) return;
  for (const line of readFileSync(file, 'utf8').split(/\r?\n/)) {
    const m = line.match(/^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$/);
    if (!m || process.env[m[1]] !== undefined) continue;
    process.env[m[1]] = m[2].replace(/^(['"])(.*)\1$/, '$2');
  }
};
loadDotenv(join(root, 'cloudflare/backend/.env'));

const fromWrangler = () => {
  const file = join(root, 'cloudflare/backend/wrangler.jsonc');
  if (!existsSync(file)) return '';
  const block = readFileSync(file, 'utf8').split(`"${env.wrangler}": {`)[1] ?? '';
  const url = block.match(/"PUBLIC_URL":\s*"([^"]*)"/)?.[1] ?? '';
  return url.includes('REPLACE') ? '' : url;
};
const api = (process.env[env.api] || fromWrangler()).replace(/\/+$/, '');
if (!api) fail(`Set ${env.api} first.`);
process.env[env.api] = api;
const publish = !flags['no-publish'];
if (publish && !flags['dry-run'] && !process.env.ADMIN_TOKEN) fail('ADMIN_TOKEN is not set (environment or cloudflare/backend/.env).');
const key = process.env.TAURI_SIGNING_PRIVATE_KEY ?? join(process.env.HOME ?? '', '.tauri/officellm-updater.key');
if (!process.env.TAURI_SIGNING_PRIVATE_KEY && !existsSync(key)) fail(`Updater signing key not found at ${key}.`);

const FILES = ['package.json', 'src-tauri/tauri.conf.json', 'src-tauri/Cargo.toml'];
const read = (f) => readFileSync(join(root, f), 'utf8');
const current = JSON.parse(read('src-tauri/tauri.conf.json')).version;

const next = (() => {
  const want = args[0] ?? 'patch';
  if (flags['keep-version']) return current;
  if (/^\d+\.\d+\.\d+$/.test(want)) return want;
  const [ma, mi, pa] = current.split('-')[0].split('.').map(Number);
  if (want === 'major') return `${ma + 1}.0.0`;
  if (want === 'minor') return `${ma}.${mi + 1}.0`;
  if (want === 'patch') return `${ma}.${mi}.${pa + 1}`;
  return fail(`Unknown bump "${want}".\n\n${HELP}`);
})();

const older = (a, b) => {
  const x = a.split('.').map(Number);
  const y = b.split('.').map(Number);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i];
  return false;
};
if (!flags['keep-version'] && !older(current, next)) fail(`${next} is not newer than ${current}.`);

const host = process.platform === 'darwin' ? 'mac' : process.platform === 'win32' ? 'windows' : 'linux';
const targets = String(flags.targets ?? (host === 'mac' ? 'mac,windows' : host)).split(',').map((t) => t.trim()).filter(Boolean);
const BUILDS = {
  mac: { extra: [], target: process.arch === 'arm64' ? 'darwin-aarch64' : 'darwin-x86_64', on: 'mac' },
  windows: { extra: host === 'windows' ? [] : ['--runner', 'cargo-xwin', '--target', 'x86_64-pc-windows-msvc'], target: 'windows-x86_64', on: 'any' },
  linux: { extra: [], target: 'linux-x86_64', on: 'linux' },
};
for (const t of targets) {
  const b = BUILDS[t];
  if (!b) fail(`Unknown target "${t}" (mac, windows, linux).`);
  if (b.on !== 'any' && b.on !== host) fail(`Target "${t}" cannot be built on ${host}.`);
}

const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
const run = (label, cmd, list, extraEnv = {}) => {
  console.log(`\n▶ ${label}\n  ${[cmd, ...list].join(' ')}`);
  if (flags['dry-run']) return true;
  const r = spawnSync(cmd, list, { cwd: root, stdio: 'inherit', env: { ...process.env, ...extraEnv } });
  return r.status === 0;
};

console.log(`OfficeLLM ${current} -> ${next} · ${flags.env ?? 'stg'} (${api}) · ${targets.join(', ')}${publish ? '' : ' · no publish'}${flags['dry-run'] ? ' · dry run' : ''}`);

const saved = Object.fromEntries([...FILES, 'src-tauri/Cargo.lock'].filter((f) => existsSync(join(root, f))).map((f) => [f, read(f)]));
const restore = () => { for (const [f, text] of Object.entries(saved)) writeFileSync(join(root, f), text); };

if (next !== current) {
  if (!run(`bump ${current} -> ${next}`, process.execPath, ['scripts/app-release.mjs', 'bump', next])) fail('bump failed');
}

const started = Date.now();
for (const t of targets) {
  const locale = { LANG: 'en_US.UTF-8', LC_ALL: 'en_US.UTF-8' };
  if (process.platform === 'darwin') locale.PATH = `/usr/bin:/bin:/usr/sbin:/sbin:${process.env.PATH ?? ''}`;
  let ok = run(`build ${t}`, npm, ['run', env.build, '--', ...BUILDS[t].extra], locale);
  if (!ok && t === 'mac') ok = run(`build ${t} (retry)`, npm, ['run', env.build, '--', ...BUILDS[t].extra], locale);
  if (!ok) {
    if (next !== current) restore();
    fail(`Build for ${t} failed${next !== current ? `; version restored to ${current}` : ''}.`);
  }
}

if (publish) {
  const ok = run('publish update', process.execPath, [
    'scripts/app-release.mjs', 'publish',
    '--target', targets.map((t) => BUILDS[t].target).join(','),
    '--since', String(started),
    '--channel', String(flags.channel ?? 'stable'),
    '--notes', String(flags.notes ?? ''),
  ], { OFFICELLM_API: api });
  if (!ok) fail(`Built ${next} but publishing failed. Retry with: npm run ${env.release} -- publish --notes "..."`);
}

const downloads = flags.env === 'prod' && !flags['no-downloads'];
if (downloads) {
  const list = ['scripts/downloads.mjs', 'publish', '--version', next, '--targets', targets.filter((t) => t !== 'linux').join(',')];
  if (flags.notes !== undefined) list.push('--notes', String(flags.notes));
  if (flags['no-deploy']) list.push('--no-deploy');
  if (!run('publish downloads', process.execPath, list)) fail(`Built ${next} but the downloads step failed. Retry with: npm run downloads -- publish --version ${next}`);
}

console.log(`\n✓ OfficeLLM ${next}${publish ? ' published' : ' built'}${downloads ? ', on the download page' : ''}.`);
if (next !== current) console.log(`  Version files changed: ${FILES.join(', ')}. Commit them when ready.`);
