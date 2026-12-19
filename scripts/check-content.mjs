import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const tauriDir = join(resolve(dirname(fileURLToPath(import.meta.url)), '..'), 'src-tauri');
const { resources } = JSON.parse(readFileSync(join(tauriDir, 'tauri.bundle.conf.json'), 'utf8')).bundle;

const filled = (path) => existsSync(path) && (statSync(path).isFile() || readdirSync(path).length > 0);
const sources = Object.keys(resources);
const missing = sources.filter((source) => !filled(join(tauriDir, source)));

if (!sources.length || missing.length) {
  console.error(`Market content is missing from this checkout:\n${missing.map((m) => `  ${m}`).join('\n')}`);
  process.exit(1);
}
console.log(`Market content is complete (${sources.length} entries).`);
