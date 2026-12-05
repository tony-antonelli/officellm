import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateRawSync } from 'node:zlib';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const [command = 'help', ...rest] = process.argv.slice(2);

const flags = {};
const args = [];
for (let i = 0; i < rest.length; i++) {
  const a = rest[i];
  if (!a.startsWith('--')) { args.push(a); continue; }
  const [k, v] = a.slice(2).split('=');
  if (v !== undefined) flags[k] = v;
  else if (rest[i + 1] && !rest[i + 1].startsWith('--') && !['force', 'no-activate', 'no-build', 'dry-run', 'json'].includes(k)) flags[k] = rest[++i];
  else flags[k] = true;
}

const api = (process.env.OFFICELLM_API ?? process.env.MARKET_API ?? '').replace(/\/+$/, '');
const token = process.env.ADMIN_TOKEN ?? '';
const channel = flags.channel ?? process.env.OFFICELLM_UI_CHANNEL ?? 'stable';

const HELP = `OfficeLLM UI bundles

  npm run ui:publish -- [--version <v>] [--app-version 0.1.x] [--message "..."] [--channel stable]
                        [--force] [--no-activate] [--no-build] [--dry-run]
  npm run ui:bundles -- list
  npm run ui:bundles -- activate <version|id|builtin>
  npm run ui:bundles -- rollback
  npm run ui:bundles -- enable|disable <version|id>
  npm run ui:bundles -- force <version|id> on|off
  npm run ui:bundles -- delete <version|id>
  npm run ui:bundles -- history
  npm run ui:bundles -- console

  Every command accepts --channel <name> (default: stable).
  Environment: OFFICELLM_API (server URL), ADMIN_TOKEN.
  Staging: npm run ui:publish:stg / ui:bundles:stg use OFFICELLM_API_STAGING.`;

const fail = (msg) => { console.error(msg); process.exit(1); };
const need = () => { if (!api || !token) fail('Set OFFICELLM_API and ADMIN_TOKEN first.\n\n' + HELP); };

const call = async (path, init = {}) => {
  const res = await fetch(`${api}/admin/app${path}`, { ...init, headers: { authorization: `Bearer ${token}`, ...(init.headers ?? {}) } });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) fail(`${init.method ?? 'GET'} ${path} -> ${res.status} ${body.error ?? ''}`.trim());
  return body;
};
const json = (method, body) => ({ method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

const walk = (dir) => readdirSync(dir).flatMap((name) => {
  if (name === '.DS_Store') return [];
  const p = join(dir, name);
  return statSync(p).isDirectory() ? walk(p) : [p];
});

const zip = (dir) => {
  const files = walk(dir).sort();
  const local = [];
  const central = [];
  let offset = 0;
  for (const file of files) {
    const name = Buffer.from(relative(dir, file).split(sep).join('/'));
    const data = readFileSync(file);
    const packed = deflateRawSync(data, { level: 9 });
    const stored = packed.length >= data.length;
    const body = stored ? data : packed;
    const crc = crc32(data);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(0x0800, 6);
    head.writeUInt16LE(stored ? 0 : 8, 8);
    head.writeUInt32LE(0x00210000, 10);
    head.writeUInt32LE(crc, 14);
    head.writeUInt32LE(body.length, 18);
    head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(name.length, 26);
    local.push(head, name, body);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(20, 4);
    entry.writeUInt16LE(20, 6);
    entry.writeUInt16LE(0x0800, 8);
    entry.writeUInt16LE(stored ? 0 : 8, 10);
    entry.writeUInt32LE(0x00210000, 12);
    entry.writeUInt32LE(crc, 16);
    entry.writeUInt32LE(body.length, 20);
    entry.writeUInt32LE(data.length, 24);
    entry.writeUInt16LE(name.length, 28);
    entry.writeUInt32LE(offset, 42);
    central.push(entry, name);
    offset += head.length + name.length + body.length;
  }
  const dirSize = central.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(dirSize, 12);
  end.writeUInt32LE(offset, 16);
  return { bytes: Buffer.concat([...local, ...central, end]), files: files.length };
};

const stamp = () => {
  const d = new Date();
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}.${p(d.getHours())}${p(d.getMinutes())}`;
};

const size = (n) => (n > 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.round(n / 1024)} KB`);
const when = (ms) => new Date(ms).toISOString().replace('T', ' ').slice(0, 16);

const load = async () => {
  const data = await call(`/bundles?channel=${encodeURIComponent(channel)}`);
  const active = data.channels.find((c) => c.channel === channel)?.activeId ?? null;
  return { bundles: data.bundles, active };
};

const find = async (ref) => {
  if (!ref) fail('Name a bundle by version or id.');
  const { bundles, active } = await load();
  const hit = bundles.find((b) => b.version === ref || b.id === ref || b.id.startsWith(ref));
  if (!hit) fail(`No bundle "${ref}" on channel ${channel}.`);
  return { bundle: hit, active };
};

const commands = {
  async publish() {
    const [major, minor] = pkg.version.split('.');
    const version = flags.version ?? `${pkg.version}+${stamp()}`;
    const appVersion = flags['app-version'] ?? `${major}.${minor}.x`;
    const message = typeof flags.message === 'string' ? flags.message : '';
    const activate = !flags['no-activate'];
    if (!flags['no-build']) execFileSync('npm', ['run', 'build'], { cwd: root, stdio: 'inherit', shell: process.platform === 'win32' });
    const dist = join(root, 'dist');
    try { statSync(join(dist, 'index.html')); } catch { fail('dist/index.html is missing, run the build first.'); }
    const { bytes, files } = zip(dist);
    const sha = createHash('sha256').update(bytes).digest('hex');
    console.log(`bundle ${version} · ${files} files · ${size(bytes.length)} · app ${appVersion} · channel ${channel}`);
    if (flags['dry-run']) {
      const out = join(root, 'dist-bundle.zip');
      writeFileSync(out, bytes);
      console.log(`dry run, wrote ${relative(root, out)} (sha256 ${sha.slice(0, 12)})`);
      return;
    }
    need();
    const meta = { channel, version, appVersion, message, files, force: !!flags.force, activate };
    const res = await call('/bundles', {
      method: 'PUT',
      headers: { 'content-type': 'application/zip', 'x-bundle-meta': encodeURIComponent(JSON.stringify(meta)) },
      body: bytes,
    });
    if (res.bundle.sha256 !== sha) fail('Server stored a different checksum, check the upload.');
    console.log(`published ${res.bundle.id}${activate ? ' and made it active' : ' (not active yet)'}`);
  },
  async list() {
    need();
    const { bundles, active } = await load();
    if (flags.json) return console.log(JSON.stringify({ channel, active, bundles }, null, 2));
    console.log(`channel ${channel}: active ${bundles.find((b) => b.id === active)?.version ?? 'builtin'}`);
    for (const b of bundles) {
      const tags = [b.id === active && 'ACTIVE', !b.enabled && 'disabled', b.force && 'force'].filter(Boolean).join(' ');
      console.log(`  ${b.id.slice(0, 8)}  ${b.version.padEnd(24)} app ${b.appVersion.padEnd(8)} ${size(b.size).padStart(8)}  ${when(b.createdAt)}  ${tags}  ${b.message}`);
    }
  },
  async activate() {
    need();
    const ref = args[0];
    if (ref === 'builtin') {
      await call(`/channels/${channel}/active`, json('POST', { id: null }));
      return console.log(`channel ${channel} now serves the built-in UI`);
    }
    const { bundle } = await find(ref);
    await call(`/channels/${channel}/active`, json('POST', { id: bundle.id }));
    console.log(`channel ${channel} now serves ${bundle.version}`);
  },
  async rollback() {
    need();
    const r = await call(`/channels/${channel}/rollback`, { method: 'POST' });
    const { bundles } = await load();
    console.log(`rolled back to ${bundles.find((b) => b.id === r.activeId)?.version ?? 'builtin'}`);
  },
  async enable() { await toggle(true); },
  async disable() { await toggle(false); },
  async force() {
    need();
    const { bundle } = await find(args[0]);
    const on = (args[1] ?? 'on') !== 'off';
    await call(`/bundles/${bundle.id}`, json('PATCH', { force: on }));
    console.log(`${bundle.version}: force ${on ? 'on' : 'off'}`);
  },
  async delete() {
    need();
    const { bundle } = await find(args[0]);
    await call(`/bundles/${bundle.id}`, { method: 'DELETE' });
    console.log(`deleted ${bundle.version}`);
  },
  async history() {
    need();
    const { events } = await call(`/events?channel=${encodeURIComponent(channel)}`);
    for (const e of events) console.log(`  ${when(e.at)}  ${e.action.padEnd(9)} ${e.bundle_id?.slice(0, 8) ?? 'builtin '}  ${e.detail}`);
  },
  async console() {
    if (!api) fail('Set OFFICELLM_API first.');
    console.log(`${api}/admin/console`);
  },
  async help() { console.log(HELP); },
};

async function toggle(enabled) {
  need();
  const { bundle } = await find(args[0]);
  await call(`/bundles/${bundle.id}`, json('PATCH', { enabled }));
  console.log(`${bundle.version}: ${enabled ? 'enabled' : 'disabled'}`);
}

const run = commands[command];
if (!run) fail(`Unknown command "${command}".\n\n${HELP}`);
await run();
