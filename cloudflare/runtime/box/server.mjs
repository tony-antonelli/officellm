import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { dirname, join, relative } from 'node:path';
import { homedir } from 'node:os';
import { createInterface } from 'node:readline';
import { Parser } from './parser.mjs';

const WORK = '/work/project';
const BUILD = '/work/build';
const BUILD_MS = 5 * 60 * 1000;
let building = false;
const SESSIONS = join(homedir(), '.claude', 'projects', WORK.replace(/[^A-Za-z0-9]/g, '-'));
const MAX_BODY = 200 * 1024 * 1024;
const TURN_MS = 15 * 60 * 1000;
const SKIP = new Set(['.git', 'node_modules', '.claude']);
const MAX_FILE = 50 * 1024 * 1024;
const JUNK = /^(core(\.\d+)?|.*\.core)$/;
let busy = false;

const sha = (buf) => createHash('sha256').update(buf).digest('hex');
const safe = (p) => typeof p === 'string' && p.length > 0 && !p.startsWith('/') && !p.split('/').some((x) => x === '..' || x === '');

async function readBody(req) {
  const chunks = [];
  let size = 0;
  for await (const c of req) {
    size += c.length;
    if (size > MAX_BODY) throw new Error('too_large');
    chunks.push(c);
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}

async function walk(dir, out = []) {
  for (const e of await readdir(dir, { withFileTypes: true })) {
    if (SKIP.has(e.name)) continue;
    const p = join(dir, e.name);
    if (e.isDirectory()) await walk(p, out);
    else if (e.isFile() && !JUNK.test(e.name) && (await stat(p)).size <= MAX_FILE) out.push(p);
  }
  return out;
}

async function snapshot() {
  const out = new Map();
  for (const p of await walk(WORK)) out.set(relative(WORK, p), sha(await readFile(p)));
  return out;
}

async function prepare(body) {
  await rm(WORK, { recursive: true, force: true });
  await mkdir(WORK, { recursive: true });
  for (const [p, b64] of Object.entries(body.files ?? {})) {
    if (!safe(p)) continue;
    const full = join(WORK, p);
    await mkdir(dirname(full), { recursive: true });
    await writeFile(full, Buffer.from(b64, 'base64'));
  }
  await mkdir(SESSIONS, { recursive: true });
  if (body.session && body.sessionLog && /^[A-Za-z0-9-]{8,64}$/.test(body.session)) {
    await writeFile(join(SESSIONS, `${body.session}.jsonl`), Buffer.from(body.sessionLog, 'base64'));
  }
}

function args(body) {
  const a = [
    '-p', String(body.prompt ?? ''),
    '--output-format', 'stream-json',
    '--verbose',
    '--include-partial-messages',
    '--permission-mode', 'bypassPermissions',
    '--disallowedTools', 'Bash', 'BashOutput', 'KillShell', 'WebFetch', 'WebSearch', 'Task', 'NotebookEdit',
    '--max-turns', String(Math.min(Math.max(Number(body.maxTurns) || 40, 1), 100)),
  ];
  if (body.system) a.push('--append-system-prompt', String(body.system));
  if (body.model) a.push('--model', String(body.model));
  if (body.session && body.sessionLog) a.push('--resume', String(body.session));
  return a;
}

async function turn(body, write) {
  await prepare(body);
  const before = await snapshot();
  const parser = new Parser();
  let session = body.session ?? null;
  const child = spawn('sh', ['-c', 'ulimit -c 0; exec claude "$@"', 'claude', ...args(body)], {
    cwd: WORK,
    env: {
      PATH: process.env.PATH,
      HOME: homedir(),
      ANTHROPIC_BASE_URL: String(body.apiBase ?? ''),
      ANTHROPIC_API_KEY: String(body.apiKey ?? ''),
      ...(body.model ? {
        ANTHROPIC_MODEL: String(body.model),
        ANTHROPIC_SMALL_FAST_MODEL: String(body.model),
        ANTHROPIC_DEFAULT_OPUS_MODEL: String(body.model),
        ANTHROPIC_DEFAULT_SONNET_MODEL: String(body.model),
        ANTHROPIC_DEFAULT_HAIKU_MODEL: String(body.model),
        CLAUDE_CODE_SUBAGENT_MODEL: String(body.model),
      } : {}),
      DISABLE_AUTOUPDATER: '1',
      DISABLE_TELEMETRY: '1',
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let stderr = '';
  child.stderr.on('data', (d) => { if (stderr.length < 8000) stderr += d.toString(); });
  const timer = setTimeout(() => child.kill('SIGTERM'), TURN_MS);
  const lines = createInterface({ input: child.stdout });
  for await (const line of lines) {
    let o;
    try { o = JSON.parse(line); } catch { continue; }
    for (const ev of parser.line(o)) {
      if (ev.k === 'session') session = ev.id;
      write({ ev });
    }
  }
  const code = await new Promise((r) => (child.exitCode !== null ? r(child.exitCode) : child.once('close', r)));
  clearTimeout(timer);
  const after = await snapshot();
  const changed = {};
  for (const [p, h] of after) if (before.get(p) !== h) changed[p] = (await readFile(join(WORK, p))).toString('base64');
  const deleted = [...before.keys()].filter((p) => !after.has(p));
  let sessionLog = null;
  if (session) {
    const f = join(SESSIONS, `${session}.jsonl`);
    if (await stat(f).then(() => true, () => false)) sessionLog = (await readFile(f)).toString('base64');
  }
  write({ done: { code, stderr: code === 0 ? '' : stderr, changed, deleted, session, sessionLog } });
}

function run(bin, argv, cwd, ms) {
  return new Promise((done) => {
    const child = spawn(bin, argv, { cwd, stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '';
    const keep = (d) => { out = (out + d.toString()).slice(-60000); };
    child.stdout.on('data', keep);
    child.stderr.on('data', keep);
    const timer = setTimeout(() => child.kill('SIGKILL'), ms);
    child.on('error', (e) => { clearTimeout(timer); done({ code: -1, out: String(e.message) }); });
    child.on('close', (code) => { clearTimeout(timer); done({ code, out }); });
  });
}

async function build(body) {
  const main = typeof body.main === 'string' && safe(body.main) ? body.main : 'main.tex';
  await rm(BUILD, { recursive: true, force: true });
  await mkdir(BUILD, { recursive: true });
  for (const [p, b64] of Object.entries(body.files ?? {})) {
    if (!safe(p)) continue;
    const dest = join(BUILD, p);
    await mkdir(dirname(dest), { recursive: true });
    await writeFile(dest, Buffer.from(String(b64), 'base64'));
  }
  const out = join(BUILD, '.out');
  await mkdir(out, { recursive: true });
  const r = await run('tectonic', ['-X', 'compile', main, '--outdir', '.out', '--keep-logs'], BUILD, BUILD_MS);
  const errors = r.out.split('\n').filter((l) => l.startsWith('error') || l.startsWith('!')).slice(0, 20);
  const pdf = join(out, `${main.replace(/^.*\//, '').replace(/\.[^.]+$/, '')}.pdf`);
  const bytes = r.code === 0 ? await readFile(pdf).catch(() => null) : null;
  return { ok: !!bytes, errors: bytes ? [] : (errors.length ? errors : ['build_failed']), log: r.out.slice(-8000), pdf: bytes ? bytes.toString('base64') : null };
}

createServer(async (req, res) => {
  if (req.method === 'GET' && req.url === '/health') { res.end('ok'); return; }
  if (req.method === 'POST' && req.url === '/build') {
    if (building) { res.statusCode = 409; res.end(JSON.stringify({ error: 'busy' })); return; }
    building = true;
    try {
      const result = await build(await readBody(req));
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result));
    } catch (e) {
      res.writeHead(500, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ ok: false, errors: [String(e?.message ?? e)], log: '', pdf: null }));
    } finally {
      building = false;
    }
    return;
  }
  if (req.method !== 'POST' || req.url !== '/turn') { res.statusCode = 404; res.end(); return; }
  if (busy) { res.statusCode = 409; res.end(JSON.stringify({ error: 'busy' })); return; }
  busy = true;
  try {
    const body = await readBody(req);
    res.writeHead(200, { 'content-type': 'application/x-ndjson' });
    await turn(body, (o) => res.write(`${JSON.stringify(o)}\n`));
  } catch (e) {
    if (!res.headersSent) res.writeHead(500, { 'content-type': 'application/x-ndjson' });
    res.write(`${JSON.stringify({ ev: { k: 'error', text: String(e?.message ?? e) } })}\n`);
  } finally {
    busy = false;
    res.end();
  }
}).listen(8080);
