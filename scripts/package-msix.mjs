import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const tauriDir = join(root, 'src-tauri');
const packaging = join(root, 'packaging', 'msix');

const option = (name) => {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
};
const flag = (name) => process.argv.includes(name);

const target = option('--target') ?? 'x86_64-pc-windows-msvc';
const configs = process.argv.flatMap((a, i) => (a === '--config' ? [process.argv[i + 1]] : []));
const stageOnly = flag('--stage-only');

const fail = (message) => {
  console.error(message);
  process.exit(1);
};

const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'));

const identity = readJson(join(packaging, 'identity.json'));
for (const key of ['name', 'publisher', 'publisherDisplayName']) {
  if (!identity[key]) fail(`packaging/msix/identity.json: "${key}" is empty. Copy it from Partner Center, Product identity.`);
}

const base = readJson(join(tauriDir, 'tauri.conf.json'));
const extra = configs.map((c) => readJson(resolve(root, c)));
const pick = (key) => [base, ...extra].map((c) => c.bundle?.[key]).filter((v) => v !== undefined && v !== null);

const version = base.version.split('-')[0].split('.').concat(['0', '0', '0']).slice(0, 3).join('.') + '.0';

const releaseDir = join(tauriDir, 'target', target, 'release');
const exe = join(releaseDir, `${readFileSync(join(tauriDir, 'Cargo.toml'), 'utf8').match(/^name\s*=\s*"([^"]+)"/m)[1]}.exe`);
if (!existsSync(exe)) fail(`${exe} not found. Run tauri build --target ${target} --no-bundle first.`);

const stage = join(tauriDir, 'target', target, 'msix');
rmSync(stage, { recursive: true, force: true });
mkdirSync(join(stage, 'Assets'), { recursive: true });

copyFileSync(exe, join(stage, 'OfficeLLM.exe'));

for (const bins of pick('externalBin')) {
  for (const bin of bins) {
    const name = `${basename(bin)}.exe`;
    const built = join(releaseDir, name);
    if (!existsSync(built)) fail(`${built} not found`);
    copyFileSync(built, join(stage, name));
  }
}

const resources = new Set();
for (const entry of pick('resources')) {
  if (Array.isArray(entry)) fail('bundle.resources as a list is not supported here; use the source-to-target map');
  for (const dest of Object.values(entry)) resources.add(dest);
}
for (const dest of resources) {
  const built = join(releaseDir, dest);
  if (!existsSync(built)) fail(`${built} not found`);
  const out = join(stage, dest);
  mkdirSync(dirname(out), { recursive: true });
  if (statSync(built).isDirectory()) cpSync(built, out, { recursive: true });
  else copyFileSync(built, out);
}

for (const icon of ['StoreLogo.png', 'Square44x44Logo.png', 'Square150x150Logo.png']) {
  copyFileSync(join(tauriDir, 'icons', icon), join(stage, 'Assets', icon));
}

const xml = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const manifest = readFileSync(join(packaging, 'AppxManifest.xml'), 'utf8')
  .replaceAll('{{NAME}}', xml(identity.name))
  .replaceAll('{{PUBLISHER}}', xml(identity.publisher))
  .replaceAll('{{PUBLISHER_DISPLAY_NAME}}', xml(identity.publisherDisplayName))
  .replaceAll('{{VERSION}}', version);
writeFileSync(join(stage, 'AppxManifest.xml'), manifest);

if (stageOnly) {
  console.log(stage);
  process.exit(0);
}

const sdkTool = (tool) => {
  const kits = 'C:\\Program Files (x86)\\Windows Kits\\10\\bin';
  if (!existsSync(kits)) fail(`Windows SDK not found at ${kits}`);
  const found = readdirSync(kits)
    .filter((v) => /^10\.\d+\.\d+\.\d+$/.test(v) && existsSync(join(kits, v, 'x64', tool)))
    .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))
    .pop();
  if (!found) fail(`${tool} not found in the Windows SDK`);
  return join(kits, found, 'x64', tool);
};

const outDir = join(tauriDir, 'target', target, 'release', 'bundle', 'msix');
mkdirSync(outDir, { recursive: true });
const out = join(outDir, `OfficeLLM_${base.version}_x64.msix`);
execFileSync(sdkTool('makeappx.exe'), ['pack', '/o', '/d', stage, '/p', out], { stdio: 'inherit' });
console.log(out);
