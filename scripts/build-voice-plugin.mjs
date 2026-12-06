import { execFileSync } from 'node:child_process';
import { createWriteStream, existsSync, mkdirSync, rmSync } from 'node:fs';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';
import path from 'node:path';
import os from 'node:os';

const root = path.resolve(import.meta.dirname, '..', 'content', 'resources', 'plugins', 'reels-voice');
const targets = {
  'darwin-aarch64': 'aarch64-apple-darwin',
  'darwin-x86_64': 'x86_64-apple-darwin',
  'linux-x86_64': 'x86_64-unknown-linux-gnu',
  'windows-x86_64': 'x86_64-pc-windows-msvc',
};
const host = `${{ darwin: 'darwin', linux: 'linux', win32: 'windows' }[process.platform]}-${{ arm64: 'aarch64', x64: 'x86_64' }[process.arch]}`;
const platform = process.argv[2] || host;
const wheelTags = {
  'darwin-aarch64': ['macosx_11_0_arm64'],
  'darwin-x86_64': ['macosx_10_13_x86_64', 'macosx_11_0_x86_64'],
  'linux-x86_64': ['manylinux_2_28_x86_64', 'manylinux_2_17_x86_64', 'manylinux2014_x86_64'],
  'windows-x86_64': ['win_amd64'],
};
const cross = platform !== host;
const triple = targets[platform];
if (!triple) {
  console.error(`Unsupported platform ${platform}`);
  process.exit(1);
}

const rel = await (await fetch('https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest', { headers: { 'User-Agent': 'officellm-build' } })).json();
const asset = rel.assets.find((a) => new RegExp(`^cpython-3\\.12\\.\\d+\\+\\d+-${triple}-install_only_stripped\\.tar\\.gz$`).test(a.name));
if (!asset) throw new Error(`No Python 3.12 build for ${triple} in ${rel.tag_name}`);

const out = path.join(root, 'platforms', platform, 'bin');
const py = path.join(out, 'python');
rmSync(py, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const archive = path.join(os.tmpdir(), asset.name);
if (!existsSync(archive)) {
  console.log(`Downloading ${asset.name}`);
  const res = await fetch(asset.browser_download_url);
  await pipeline(Readable.fromWeb(res.body), createWriteStream(archive));
}
execFileSync('tar', ['-xzf', archive, '-C', out], { stdio: 'inherit' });

const exe = platform.startsWith('windows') ? path.join(py, 'python.exe') : path.join(py, 'bin', 'python3.12');
const site = platform.startsWith('windows') ? path.join(py, 'Lib', 'site-packages') : path.join(py, 'lib', 'python3.12', 'site-packages');
const hostPython = process.env.BUILD_PYTHON || 'python3';
const pip = (...args) => cross
  ? execFileSync(hostPython, ['-m', 'pip', 'install', '--no-cache-dir', '--disable-pip-version-check', '--target', site, '--upgrade',
    '--python-version', '3.12', '--implementation', 'cp', '--only-binary=:all:', ...wheelTags[platform].flatMap((t) => ['--platform', t]), ...args], { stdio: 'inherit' })
  : execFileSync(exe, ['-I', '-m', 'pip', 'install', '--no-cache-dir', '--disable-pip-version-check', ...args], { stdio: 'inherit' });
if (!platform.startsWith('darwin')) pip('torch', '--index-url', 'https://download.pytorch.org/whl/cpu', '--extra-index-url', 'https://pypi.org/simple');
pip('kokoro', 'soundfile', 'vieneu', ...(platform.startsWith('darwin') ? [] : ['--extra-index-url', 'https://download.pytorch.org/whl/cpu']));
if (!cross) execFileSync(exe, ['-I', '-c', 'import vieneu, kokoro, soundfile; print("ok")'], { stdio: 'inherit' });
console.log(`Built ${out}`);
