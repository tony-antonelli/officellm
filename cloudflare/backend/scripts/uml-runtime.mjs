import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { createReadStream, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const plugin = resolve(here, '../../../resources/plugins/uml');
const cache = resolve(process.argv[2] ?? join(here, '../.cache/jdk'));
const FEATURE = 21;
const MODULES = 'java.base,java.desktop,java.logging,java.prefs,jdk.unsupported';
const TARGETS = [
  { platform: 'darwin-aarch64', os: 'mac', arch: 'aarch64' },
  { platform: 'darwin-x86_64', os: 'mac', arch: 'x64' },
  { platform: 'windows-x86_64', os: 'windows', arch: 'x64' },
  { platform: 'linux-x86_64', os: 'linux', arch: 'x64' },
];
const HOST = process.platform === 'darwin' ? (process.arch === 'arm64' ? 'darwin-aarch64' : 'darwin-x86_64') : process.platform === 'win32' ? 'windows-x86_64' : 'linux-x86_64';

const sha256 = (file) => new Promise((ok, fail) => {
  const h = createHash('sha256');
  createReadStream(file).on('data', (d) => h.update(d)).on('end', () => ok(h.digest('hex'))).on('error', fail);
});

async function fetchJdk(t) {
  const res = await fetch(`https://api.adoptium.net/v3/assets/latest/${FEATURE}/hotspot?os=${t.os}&architecture=${t.arch}&image_type=jdk`);
  if (!res.ok) throw new Error(`${t.platform}: Adoptium ${res.status}`);
  const pkg = (await res.json())[0].binary.package;
  const dir = join(cache, `dl-${t.os}-${t.arch}`);
  mkdirSync(dir, { recursive: true });
  const file = join(dir, pkg.name);
  if (!existsSync(file) || (await sha256(file)) !== pkg.checksum) {
    console.log(`download ${pkg.name} (${Math.round(pkg.size / 1e6)} MB)`);
    const bin = await fetch(pkg.link);
    if (!bin.ok) throw new Error(`${pkg.name}: ${bin.status}`);
    writeFileSync(file, Buffer.from(await bin.arrayBuffer()));
  }
  if ((await sha256(file)) !== pkg.checksum) throw new Error(`${pkg.name}: checksum mismatch`);
  return file;
}

function unpack(file, into) {
  rmSync(into, { recursive: true, force: true });
  mkdirSync(into, { recursive: true });
  if (file.endsWith('.zip')) execFileSync('unzip', ['-q', file, '-d', into]);
  else execFileSync('tar', ['-xzf', file, '-C', into]);
  const top = join(into, readdirSync(into).find((n) => n.startsWith('jdk')));
  return existsSync(join(top, 'Contents/Home')) ? join(top, 'Contents/Home') : top;
}

const jdks = {};
for (const t of TARGETS) jdks[t.platform] = unpack(await fetchJdk(t), join(cache, `x-${t.platform}`));
const jlink = join(jdks[HOST], 'bin', process.platform === 'win32' ? 'jlink.exe' : 'jlink');

for (const t of TARGETS) {
  const out = join(plugin, 'platforms', t.platform, 'bin', 'jre');
  rmSync(out, { recursive: true, force: true });
  mkdirSync(dirname(out), { recursive: true });
  execFileSync(jlink, [
    '--module-path', join(jdks[t.platform], 'jmods'),
    '--add-modules', MODULES,
    '--strip-debug', '--no-man-pages', '--no-header-files', '--compress=zip-9',
    '--output', out,
  ], { stdio: 'inherit' });
  console.log(`${t.platform}: ${execFileSync('du', ['-sh', out]).toString().split('\t')[0]}`);
}
