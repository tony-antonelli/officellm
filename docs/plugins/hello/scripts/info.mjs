import { readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const root = process.argv[2] ?? process.env.OFFICELLM_PROJECT ?? '.';
const skip = new Set(['.git', 'node_modules', 'build', '.officellm']);
let files = 0;
let bytes = 0;
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    if (skip.has(name)) continue;
    const p = join(dir, name);
    const s = statSync(p);
    if (s.isDirectory()) walk(p);
    else { files += 1; bytes += s.size; }
  }
};
walk(root);
console.log(`${files} files, ${(bytes / 1024).toFixed(0)} KiB`);
console.log(`Platform: ${process.env.OFFICELLM_PLATFORM}`);
