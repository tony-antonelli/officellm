import { execFileSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const backend = fileURLToPath(new URL('../../backend/', import.meta.url));
const token = `olm_${randomBytes(32).toString('base64url')}`;
const id = createHash('sha256').update(token).digest('hex');
const now = Date.now();
const sql = [
  `INSERT OR IGNORE INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES ('dev-user', 'Dev User', 'dev@localhost', NULL, ${now}, ${now})`,
  `INSERT INTO sessions (id, user_id, device, created_at, last_seen_at, expires_at) VALUES ('${id}', 'dev-user', 'Web dev', ${now}, ${now}, ${now + 86_400_000})`,
].join('; ');

execFileSync('npx', ['wrangler', 'd1', 'execute', 'officellm', '--local', '--command', sql], { cwd: backend, stdio: 'ignore' });
console.log(`http://localhost:5173/app/auth/dev?token=${token}`);
