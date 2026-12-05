import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const VERSION = '0.17.0';
const ASSETS = {
  'aarch64-apple-darwin': { file: `tectonic-${VERSION}-aarch64-apple-darwin.tar.gz`, sha256: 'a3f1cac7c5678f01661a92212f58480ae3b0634115d880dbc59e2953ded45667' },
  'x86_64-apple-darwin': { file: `tectonic-${VERSION}-x86_64-apple-darwin.tar.gz`, sha256: '7c90ef5b6ddb1eb1937e4337add5237b79338e4b9676459fa91187d24d6cdf80' },
  'x86_64-pc-windows-msvc': { file: `tectonic-${VERSION}-x86_64-pc-windows-msvc.zip`, sha256: 'f61ce51f0b0ade1015b7de7ef368541c5424e9756ecbd0d7af97d6d48030845f' },
};

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const outDir = join(root, 'src-tauri', 'binaries');

const hostTriple = () => {
  const out = execFileSync('rustc', ['-vV'], { encoding: 'utf8' });
  return out.split('\n').find((l) => l.startsWith('host:'))?.slice(5).trim();
};

const args = process.argv.slice(2);
const targets = args.includes('--all') ? Object.keys(ASSETS) : args.filter((a) => !a.startsWith('--'));
if (targets.length === 0) targets.push(hostTriple());

const find = (dir, name) => {
  for (const entry of readdirSync(dir)) {
    const p = join(dir, entry);
    if (statSync(p).isDirectory()) {
      const hit = find(p, name);
      if (hit) return hit;
    } else if (entry === name) return p;
  }
  return null;
};

mkdirSync(outDir, { recursive: true });
for (const triple of targets) {
  const asset = ASSETS[triple];
  if (!asset) {
    console.error(`No Tectonic build for ${triple}. Known: ${Object.keys(ASSETS).join(', ')}`);
    process.exit(1);
  }
  const exe = triple.includes('windows') ? '.exe' : '';
  const dest = join(outDir, `tectonic-${triple}${exe}`);
  const stamp = `${dest}.version`;
  if (existsSync(dest) && existsSync(stamp) && readFileSync(stamp, 'utf8') === asset.sha256) {
    console.log(`tectonic ${VERSION} for ${triple} is ready`);
    continue;
  }
  const url = `https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40${VERSION}/${asset.file}`;
  console.log(`downloading ${asset.file}`);
  const res = await fetch(url);
  if (!res.ok) {
    console.error(`${url} -> ${res.status}`);
    process.exit(1);
  }
  const bytes = Buffer.from(await res.arrayBuffer());
  const got = createHash('sha256').update(bytes).digest('hex');
  if (got !== asset.sha256) {
    console.error(`checksum mismatch for ${asset.file}: ${got}`);
    process.exit(1);
  }
  const work = mkdtempSync(join(tmpdir(), 'officellm-tectonic-'));
  try {
    const archive = join(work, asset.file);
    writeFileSync(archive, bytes);
    const unpacked = join(work, 'out');
    mkdirSync(unpacked);
    execFileSync('tar', ['-xf', archive, '-C', unpacked], { stdio: 'inherit' });
    const bin = find(unpacked, `tectonic${exe}`);
    if (!bin) {
      console.error(`tectonic${exe} not found in ${asset.file}`);
      process.exit(1);
    }
    copyFileSync(bin, dest);
    chmodSync(dest, 0o755);
    writeFileSync(stamp, asset.sha256);
    console.log(`tectonic ${VERSION} for ${triple} -> ${dest}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
