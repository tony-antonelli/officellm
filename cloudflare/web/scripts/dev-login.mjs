import { execFileSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';

const API = 'http://localhost:8787';
const backend = fileURLToPath(new URL('../../backend/', import.meta.url));
const sha = (b) => createHash('sha256').update(b).digest('hex');

function session(userId, name, email) {
  const token = `olm_${randomBytes(32).toString('base64url')}`;
  const now = Date.now();
  const sql = [
    `INSERT OR IGNORE INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES ('${userId}', '${name}', '${email}', NULL, ${now}, ${now})`,
    `INSERT INTO sessions (id, user_id, device, created_at, last_seen_at, expires_at) VALUES ('${sha(token)}', '${userId}', 'Web dev', ${now}, ${now}, ${now + 86_400_000})`,
  ].join('; ');
  execFileSync('npx', ['wrangler', 'd1', 'execute', 'officellm', '--local', '--command', sql], { cwd: backend, stdio: 'ignore' });
  return token;
}

async function call(token, path, init = {}) {
  const headers = { authorization: `Bearer ${token}`, ...(init.headers ?? {}) };
  if (typeof init.body === 'string') headers['content-type'] = 'application/json';
  const r = await fetch(`${API}${path}`, { ...init, headers });
  if (!r.ok) throw new Error(`${path} ${r.status} ${await r.text()}`);
  return r.status === 204 ? null : r.json();
}

async function project(token, name, kind, files, build) {
  const p = await call(token, '/v1/projects', { method: 'POST', body: JSON.stringify({ name, kind }) });
  const map = {};
  for (const [path, content] of Object.entries(files)) {
    const raw = Buffer.from(content);
    const hash = sha(raw);
    const zip = path.endsWith('.tex');
    await call(token, `/v1/projects/${p.id}/blobs/${hash}`, { method: 'PUT', body: zip ? gzipSync(raw) : raw, headers: zip ? { 'x-blob-encoding': 'gzip' } : {} });
    map[path] = hash;
  }
  await call(token, `/v1/projects/${p.id}/versions`, { method: 'POST', body: JSON.stringify({ parent: null, message: 'seed', meta: {}, files: map }) });
  if (build) await call(token, `/v1/projects/${p.id}/build?kind=${build.kind}`, { method: 'PUT', body: Buffer.from(build.body) });
  return p;
}

function pdf(lines) {
  const text = lines.map((l, i) => `BT /F1 ${i ? 14 : 24} Tf 72 ${720 - i * 32} Td (${l}) Tj ET`).join('\n');
  const objs = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${text.length} >>\nstream\n${text}\nendstream`,
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
  ];
  let out = '%PDF-1.4\n';
  const offsets = objs.map((o, i) => { const at = out.length; out += `${i + 1} 0 obj\n${o}\nendobj\n`; return at; });
  const xref = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n${offsets.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}`;
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return out;
}

const deck = `<!doctype html><meta charset="utf-8"><style>body{margin:0;font:32px system-ui}.ol-frame{width:100vw;height:100vh;display:grid;place-items:center;background:#fff7ed;color:#7c2d12}</style>
<section class="ol-frame"><h1>Pitch deck</h1></section><section class="ol-frame"><h1>Vấn đề</h1></section><section class="ol-frame"><h1>Giải pháp</h1></section>`;

const owner = session('dev-user', 'Dev User', 'dev@localhost');

if (process.argv.includes('--seed')) {
  const doc = await project(owner, 'Luận văn mẫu', 'docs', {
    'main.tex': '\\documentclass{article}\n\\begin{document}\n\\title{Luận văn mẫu}\n\\maketitle\n\\input{chapters/intro}\n\\end{document}\n',
    'chapters/intro.tex': '\\section{Giới thiệu}\nĐây là chương mở đầu.\nNó có vài dòng để bình luận.\n',
    'refs.bib': '@book{knuth, title={The TeXbook}, author={Knuth}, year={1984}}\n',
  }, { kind: 'pdf', body: pdf(['Luan van mau', 'Chuong 1: Gioi thieu', 'Day la ban build PDF thu.']) });
  await project(owner, 'Pitch deck', 'slides', { 'slides.md': '# Pitch deck\n\n---\n\n# Vấn đề\n' }, { kind: 'html', body: deck });
  const guest = session('dev-guest', 'Bình', 'binh@localhost');
  const invite = await call(owner, `/v1/projects/${doc.id}/invites`, { method: 'POST', body: JSON.stringify({ role: 'commenter' }) });
  await call(guest, '/v1/invites/accept', { method: 'POST', body: JSON.stringify({ token: invite.token }) });
  await call(guest, `/v1/projects/${doc.id}/comments`, { method: 'POST', body: JSON.stringify({ path: 'chapters/intro.tex', line: 2, quote: 'Đây là chương mở đầu.', body: 'Câu này nên viết rõ hơn.' }) });
}

console.log(`http://localhost:5173/app/auth/dev?token=${owner}`);
