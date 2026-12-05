import type { Bindings } from './env';

export type EventInput = {
  kind: string;
  target?: string;
  title?: string;
  detail?: Record<string, unknown>;
};

type Item = { id?: unknown; path?: unknown; label?: unknown; title?: unknown; description?: unknown };
type Meta = { name?: unknown; truth?: unknown; resources?: unknown };
type Files = Record<string, string>;

const SHARED_DIR = 'tri-thuc/';
const SKILLS = '.claude/skills/';
const PLUGINS = '.claude/plugins/';
const SAMPLE = 5;
const MAX_EVENTS = 200;

const items = (v: unknown): Item[] => (Array.isArray(v) ? v.filter((x) => x && typeof x === 'object') as Item[] : []);
const str = (v: unknown) => (typeof v === 'string' ? v : '');
const base = (p: string) => p.replace(/\/+$/, '').split('/').pop() ?? p;
const titleOf = (x: Item) => str(x.label) || str(x.title) || base(str(x.path)) || str(x.id);

function changedUnder(prefix: string, before: Files, after: Files) {
  const n = { added: 0, modified: 0, removed: 0 };
  const inside = (p: string) => prefix !== '' && (p === prefix || p.startsWith(`${prefix.replace(/\/$/, '')}/`));
  for (const [p, h] of Object.entries(after)) if (inside(p)) { if (!(p in before)) n.added++; else if (before[p] !== h) n.modified++; }
  for (const p of Object.keys(before)) if (inside(p) && !(p in after)) n.removed++;
  return n;
}

const total = (n: { added: number; modified: number; removed: number }) => n.added + n.modified + n.removed;

function diffItems(kind: string, before: Item[], after: Item[], oldFiles: Files, newFiles: Files, out: EventInput[]) {
  const was = new Map(before.map((x) => [str(x.id), x]));
  const now = new Map(after.map((x) => [str(x.id), x]));
  for (const [id, x] of now) {
    const prev = was.get(id);
    const path = str(x.path);
    const files = changedUnder(path, oldFiles, newFiles);
    if (!prev) out.push({ kind: `${kind}.add`, target: id, title: titleOf(x), detail: { path, files: files.added } });
    else if (titleOf(prev) !== titleOf(x) || str(prev.description) !== str(x.description) || total(files) > 0) {
      out.push({ kind: `${kind}.update`, target: id, title: titleOf(x), detail: { path, ...files } });
    }
  }
  for (const [id, x] of was) {
    if (now.has(id)) continue;
    const path = str(x.path);
    out.push({ kind: `${kind}.remove`, target: id, title: titleOf(x), detail: { path, files: changedUnder(path, oldFiles, newFiles).removed } });
  }
}

function folders(prefix: string, files: Files) {
  const out = new Set<string>();
  for (const p of Object.keys(files)) if (p.startsWith(prefix)) { const name = p.slice(prefix.length).split('/')[0]; if (name) out.add(name); }
  return out;
}

function diffFolders(kind: string, prefix: string, oldFiles: Files, newFiles: Files, out: EventInput[]) {
  const was = folders(prefix, oldFiles);
  const now = folders(prefix, newFiles);
  for (const name of now) {
    const files = changedUnder(prefix + name, oldFiles, newFiles);
    if (!was.has(name)) out.push({ kind: `${kind}.add`, target: name, title: name, detail: { files: files.added } });
    else if (total(files) > 0) out.push({ kind: `${kind}.update`, target: name, title: name, detail: files });
  }
  for (const name of was) if (!now.has(name)) out.push({ kind: `${kind}.remove`, target: name, title: name, detail: { files: changedUnder(prefix + name, oldFiles, newFiles).removed } });
}

export function versionEvents(parent: { meta: Meta; files: Files } | null, meta: Meta, files: Files): EventInput[] {
  if (!parent) {
    return [{ kind: 'project.share', title: str(meta.name), detail: { files: Object.keys(files).length, truth: items(meta.truth).length, resources: items(meta.resources).length } }];
  }
  const out: EventInput[] = [];
  if (str(parent.meta.name) && str(meta.name) && str(parent.meta.name) !== str(meta.name)) {
    out.push({ kind: 'project.rename', title: str(meta.name), detail: { from: str(parent.meta.name) } });
  }
  diffItems('truth', items(parent.meta.truth), items(meta.truth), parent.files, files, out);
  diffItems('resource', items(parent.meta.resources), items(meta.resources), parent.files, files, out);
  diffFolders('skill', SKILLS, parent.files, files, out);
  diffFolders('plugin', PLUGINS, parent.files, files, out);
  const own = (p: string) => !p.startsWith(SHARED_DIR) && !p.startsWith('.claude/');
  const added: string[] = []; const modified: string[] = []; const removed: string[] = [];
  for (const [p, h] of Object.entries(files)) if (own(p)) { if (!(p in parent.files)) added.push(p); else if (parent.files[p] !== h) modified.push(p); }
  for (const p of Object.keys(parent.files)) if (own(p) && !(p in files)) removed.push(p);
  if (added.length || modified.length || removed.length) {
    out.push({
      kind: 'files.change',
      detail: { added: added.length, modified: modified.length, removed: removed.length, paths: [...removed, ...added, ...modified].slice(0, SAMPLE) },
    });
  }
  return out.slice(0, MAX_EVENTS);
}

export async function recordEvents(env: Bindings, projectId: string, actor: { id: string; name: string } | null, events: EventInput[], versionId: string | null = null, at = Date.now()) {
  if (!events.length) return;
  await env.DB.batch(events.map((e) => env.DB.prepare(
    'INSERT INTO project_events (project_id, at, actor_id, actor_name, kind, target, title, version_id, detail) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
  ).bind(projectId, at, actor?.id ?? null, actor?.name ?? '', e.kind, e.target ?? '', (e.title ?? '').slice(0, 200), versionId, JSON.stringify(e.detail ?? {}))));
}

type Row = { id: number; at: number; actor_id: string | null; actor_name: string; kind: string; target: string; title: string; version_id: string | null; detail: string };

export async function listEvents(env: Bindings, projectId: string, opts: { before?: number; limit: number; kind?: string; actor?: string }) {
  const where = ['project_id = ?'];
  const args: unknown[] = [projectId];
  if (opts.before) { where.push('id < ?'); args.push(opts.before); }
  if (opts.kind) { where.push("(kind = ? OR kind LIKE ? || '.%')"); args.push(opts.kind, opts.kind); }
  if (opts.actor) { where.push('actor_id = ?'); args.push(opts.actor); }
  const rows = await env.DB.prepare(`SELECT * FROM project_events WHERE ${where.join(' AND ')} ORDER BY id DESC LIMIT ?`)
    .bind(...args, opts.limit + 1).all<Row>();
  const list = rows.results.slice(0, opts.limit).map((r) => ({
    id: r.id,
    at: r.at,
    actor: r.actor_id ? { id: r.actor_id, name: r.actor_name } : null,
    kind: r.kind,
    target: r.target,
    title: r.title,
    version: r.version_id,
    detail: JSON.parse(r.detail),
  }));
  return { events: list, more: rows.results.length > opts.limit };
}
