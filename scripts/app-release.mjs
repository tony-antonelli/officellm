import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { request } from 'node:https';
import { request as plain } from 'node:http';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const conf = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
const [command = 'help', ...rest] = process.argv.slice(2);

const flags = {};
const args = [];
for (let i = 0; i < rest.length; i++) {
  const a = rest[i];
  if (!a.startsWith('--')) { args.push(a); continue; }
  const [k, v] = a.slice(2).split('=');
  if (v !== undefined) flags[k] = v;
  else if (rest[i + 1] && !rest[i + 1].startsWith('--') && !['dry-run', 'skip-existing'].includes(k)) flags[k] = rest[++i];
  else flags[k] = true;
}

const api = (process.env.OFFICELLM_API ?? process.env.MARKET_API ?? '').replace(/\/+$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const channel = flags.channel ?? 'stable';
const version = flags.version ?? conf.version;

const HELP = `OfficeLLM app releases (self-update)

  npm run app:release -- publish [--notes "..."] [--channel stable] [--target <t,...>] [--since <ms>]
                                 [--dir <folder>] [--skip-existing] [--dry-run]
  npm run app:release -- bump <x.y.z>
  npm run app:release -- list
  npm run app:release -- disable|enable <id>
  npm run app:release -- delete <id>

  publish looks for the signed updater files that "tauri build" leaves in src-tauri/target
  (macOS .app.tar.gz, Windows -setup.exe, Linux .AppImage, each with a .sig) and uploads
  every one it finds for version ${conf.version}. --dir reads them from a folder holding the files of a
  GitHub release instead. --skip-existing passes over targets the server already has.
  Environment: OFFICELLM_API (server URL), ADMIN_TOKEN.`;

const fail = (msg) => { console.error(msg); process.exit(1); };
const need = () => { if (!api || !token) fail('Set OFFICELLM_API and ADMIN_TOKEN first.\n\n' + HELP); };

const send = (method, url, body, headers = {}) => new Promise((ok, bad) => {
  const go = url.startsWith('https:') ? request : plain;
  const req = go(url, { method, headers: { authorization: `Bearer ${token}`, ...headers, ...(body ? { 'content-length': body.length } : {}) }, timeout: 0 }, (res) => {
    let text = '';
    res.setEncoding('utf8');
    res.on('data', (d) => { text += d; });
    res.on('end', () => ok({ status: res.statusCode ?? 0, body: text }));
  });
  req.on('error', bad);
  req.end(body);
});

const retry = async (go, label, tries = 4) => {
  for (let i = 1; ; i++) {
    try {
      const res = await go();
      if (res.status < 500 || i >= tries) return res;
      console.log(`  ${label}: ${res.status}, retrying (${i}/${tries})`);
    } catch (e) {
      if (i >= tries) throw e;
      console.log(`  ${label}: ${e.code ?? e.message}, retrying (${i}/${tries})`);
    }
    await new Promise((r) => setTimeout(r, 5000 * i));
  }
};

const call = async (method, path, body) => {
  const res = await send(method, `${api}/admin/app${path}`, body ? Buffer.from(JSON.stringify(body)) : undefined, body ? { 'content-type': 'application/json' } : {});
  const json = JSON.parse(res.body || '{}');
  if (res.status >= 300) fail(`${method} ${path} -> ${res.status} ${json.error ?? ''}`.trim());
  return json;
};

const ARCH = { 'aarch64-apple-darwin': 'darwin-aarch64', 'x86_64-apple-darwin': 'darwin-x86_64', 'x86_64-pc-windows-msvc': 'windows-x86_64', 'x86_64-unknown-linux-gnu': 'linux-x86_64' };
const HOST = process.platform === 'darwin' ? (process.arch === 'arm64' ? 'darwin-aarch64' : 'darwin-x86_64') : process.platform === 'win32' ? 'windows-x86_64' : 'linux-x86_64';

const files = (dir, keep) => (existsSync(dir) ? readdirSync(dir).filter(keep).map((n) => join(dir, n)) : []);

const builtFor = (file, target) => {
  if (!target.startsWith('darwin')) return true;
  const plist = join(dirname(file), basename(file, '.tar.gz'), 'Contents/Info.plist');
  if (!existsSync(plist)) return false;
  const m = readFileSync(plist, 'utf8').match(/<key>CFBundleShortVersionString<\/key>\s*<string>([^<]+)<\/string>/);
  return m?.[1] === version;
};

const RELEASED = { 'darwin-aarch64': '_aarch64.app.tar.gz', 'darwin-x86_64': '_x64.app.tar.gz', 'windows-x86_64': '_x64-setup.exe' };

const released = (dir) => Object.entries(RELEASED)
  .map(([target, end]) => ({ target, file: join(resolve(dir), `${conf.productName}_${version}${end}`) }))
  .filter((a) => existsSync(a.file) && existsSync(`${a.file}.sig`))
  .filter((a) => !flags.target || String(flags.target).split(',').includes(a.target));

const artifacts = () => {
  if (flags.dir) return released(String(flags.dir));
  const out = [];
  const base = join(root, 'src-tauri/target');
  const roots = [{ dir: join(base, 'release'), target: HOST }, ...Object.entries(ARCH).map(([triple, target]) => ({ dir: join(base, triple, 'release'), target }))];
  for (const { dir, target } of roots) {
    const b = join(dir, 'bundle');
    const found = target.startsWith('darwin')
      ? files(join(b, 'macos'), (n) => n.endsWith('.app.tar.gz'))
      : target.startsWith('windows')
        ? files(join(b, 'nsis'), (n) => n.endsWith('-setup.exe') && n.includes(`_${version}_`))
        : files(join(b, 'appimage'), (n) => n.endsWith('.AppImage') && n.includes(`_${version}_`));
    for (const file of found) if (existsSync(`${file}.sig`) && builtFor(file, target)) out.push({ file, target });
  }
  const only = flags.target ? String(flags.target).split(',') : null;
  const since = Number(flags.since ?? 0);
  return out
    .filter((a) => !only || only.includes(a.target))
    .filter((a) => statSync(a.file).mtimeMs >= since && statSync(`${a.file}.sig`).mtimeMs >= since)
    .filter((a, i, all) => all.findIndex((b) => b.target === a.target) === i);
};

const size = (n) => (n > 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.round(n / 1024)} KB`);

if (command === 'bump') {
  const next = args[0];
  if (!/^\d+\.\d+\.\d+$/.test(next ?? '')) fail(HELP);
  for (const file of ['package.json', 'src-tauri/tauri.conf.json']) {
    const p = join(root, file);
    const json = JSON.parse(readFileSync(p, 'utf8'));
    json.version = next;
    writeFileSync(p, `${JSON.stringify(json, null, 2)}\n`);
  }
  const cargo = join(root, 'src-tauri/Cargo.toml');
  writeFileSync(cargo, readFileSync(cargo, 'utf8').replace(/^version = "[^"]+"/m, `version = "${next}"`));
  console.log(`version ${conf.version} -> ${next}`);
} else if (command === 'publish') {
  if (!flags['dry-run']) need();
  const list = artifacts();
  const missing = flags.dir && flags.target ? String(flags.target).split(',').filter((t) => !list.some((a) => a.target === t)) : [];
  if (missing.length) fail(`No signed updater files for ${version} in ${flags.dir}: ${missing.join(', ')}.`);
  if (!list.length) fail(`No signed updater files for ${version} found. Build with TAURI_SIGNING_PRIVATE_KEY set first.`);
  for (const a of list) {
    const bytes = readFileSync(a.file);
    const signature = readFileSync(`${a.file}.sig`, 'utf8').trim();
    const fileName = basename(a.file).replace(/[^0-9A-Za-z._ -]/g, '_');
    console.log(`${version} ${a.target} ${fileName} ${size(bytes.length)} · channel ${channel}`);
    if (flags['dry-run']) continue;
    const meta = { channel, version, target: a.target, notes: flags.notes ?? '', signature, fileName };
    const res = await retry(() => send('PUT', `${api}/admin/app/releases`, bytes, {
      'content-type': 'application/octet-stream',
      'x-release-meta': encodeURIComponent(JSON.stringify(meta)),
    }), a.target);
    if (res.status === 409 && flags['skip-existing']) { console.log(`  ${a.target} is already on the server`); continue; }
    if (res.status >= 300) fail(`${a.target}: ${res.status} ${res.body}`);
    console.log(`  uploaded ${a.target}`);
  }
} else if (command === 'list') {
  need();
  const { releases } = await call('GET', `/releases?channel=${encodeURIComponent(channel)}`);
  for (const r of releases) {
    console.log(`  ${r.id}  ${r.version.padEnd(12)} ${r.target.padEnd(15)} ${size(r.size).padStart(9)}  ${new Date(r.createdAt).toISOString().slice(0, 16)}  ${r.enabled ? '' : '[off]'} ${r.notes}`);
  }
  if (!releases.length) console.log('  (none)');
} else if (command === 'disable' || command === 'enable') {
  need();
  if (!args[0]) fail(HELP);
  await call('PATCH', `/releases/${args[0]}`, { enabled: command === 'enable' });
  console.log(`${command}d ${args[0]}`);
} else if (command === 'delete') {
  need();
  if (!args[0]) fail(HELP);
  await call('DELETE', `/releases/${args[0]}`);
  console.log(`deleted ${args[0]}`);
} else {
  console.log(HELP);
}
