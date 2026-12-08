import { emit } from './event';

type Args = Record<string, any>;
type Role = 'owner' | 'editor' | 'commenter' | 'viewer';
type Version = { id: string; meta: Record<string, any>; files: Record<string, string> };
type Head = { project: { id: string; name: string; kind: string; role: Role; head: string | null; createdAt: number; updatedAt: number }; head: Version | null };

export const DESKTOP_ONLY = 'Tính năng này cần app desktop';

class Unauthorized extends Error {}

const base = (path: string) => `/app/api/v1/${path}`;

async function send(path: string, init: RequestInit = {}) {
  const headers = new Headers(init.headers);
  headers.set('x-officellm', '1');
  if (typeof init.body === 'string') headers.set('content-type', 'application/json');
  const r = await fetch(base(path), { ...init, headers, cache: 'no-store' });
  if (r.status === 401) throw new Unauthorized('unauthorized');
  if (!r.ok) {
    const body = (await r.json().catch(() => ({}))) as { error?: string };
    throw new Error(body.error ?? String(r.status));
  }
  return r;
}

const get = <T>(path: string) => send(path).then((r) => r.json() as Promise<T>);
const call = <T>(path: string, body?: unknown, method = 'POST') =>
  send(path, { method, body: body === undefined ? undefined : JSON.stringify(body) }).then((r) => (r.status === 204 ? (null as T) : (r.json() as Promise<T>)));
const del = (path: string) => send(path, { method: 'DELETE' }).then(() => null);

const PREFIX = 'cloud:';
const idOf = (path: string) => {
  if (typeof path !== 'string' || !path.startsWith(PREFIX)) throw new Error(DESKTOP_ONLY);
  return path.slice(PREFIX.length);
};
const pathOf = (id: string) => `${PREFIX}${id}`;

const heads = new Map<string, Promise<Head>>();
const head = (id: string, fresh = false) => {
  if (fresh || !heads.has(id)) heads.set(id, get<Head>(`projects/${id}/head`));
  return heads.get(id)!;
};

const blobs = new Map<string, Promise<Uint8Array>>();
function blob(id: string, hash: string) {
  if (!blobs.has(hash)) {
    blobs.set(hash, send(`projects/${id}/blobs/${hash}`).then(async (r) => {
      const stream = r.headers.get('x-blob-encoding') === 'gzip' ? r.body!.pipeThrough(new DecompressionStream('gzip')) : r.body!;
      return new Uint8Array(await new Response(stream).arrayBuffer());
    }));
  }
  return blobs.get(hash)!;
}
const text = async (id: string, hash: string) => new TextDecoder().decode(await blob(id, hash));

const TEXT = /\.(tex|bib|cls|sty|bst|md|markdown|txt|typ|html?|css|js|mjs|json|ya?ml|csv|svg)$/i;

const hex = (buf: ArrayBuffer) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');

function manifestOf(h: Head) {
  const meta = h.head?.meta ?? {};
  const files = Object.keys(h.head?.files ?? {});
  const main = meta.main ?? files.find((f) => /main\.(tex|typ|html|md)$/.test(f)) ?? files.find((f) => TEXT.test(f)) ?? '';
  return {
    version: 1,
    id: h.project.id,
    name: meta.name ?? h.project.name,
    kind: meta.kind ?? h.project.kind,
    llm: '',
    template: meta.template ?? '',
    docTypes: meta.docTypes,
    main,
    created: h.project.createdAt,
    description: meta.description,
    truth: Array.isArray(meta.truth) ? meta.truth : [],
    resources: Array.isArray(meta.resources) ? meta.resources : [],
    conversations: [],
  };
}

type Build = { kind: 'pdf' | 'html'; hash: string; size: number; builtAt: number };
const getBuild = (id: string) => get<{ build: Build | null }>(`projects/${id}/build`).then((r) => r.build);

function buildState(path: string, b: Build | null) {
  return {
    project: path, status: b ? 'ok' : 'idle', version: b ? b.builtAt : 0, errors: [], log: '',
    startedAt: b?.builtAt ?? 0, finishedAt: b?.builtAt ?? 0, durationMs: 0, reason: '',
  };
}

async function syncStatus(path: string) {
  const h = await head(idOf(path));
  const role = h.project.role;
  return {
    project: path, phase: role === 'viewer' || role === 'commenter' ? 'read_only' : 'idle', cloudId: h.project.id, role,
    lastSync: Date.now(), conflicts: [], message: '', incoming: [], joining: false,
  };
}

async function writeSource(path: string, file: string, body: string) {
  const id = idOf(path);
  const h = await head(id, true);
  if (!h.head) throw new Error('no_head');
  const bytes = new TextEncoder().encode(body);
  const hash = hex(await crypto.subtle.digest('SHA-256', bytes));
  if (h.head.files[file] === hash) return null;
  await send(`projects/${id}/blobs/${hash}`, { method: 'PUT', body: bytes, headers: { 'content-type': 'application/octet-stream' } });
  blobs.set(hash, Promise.resolve(bytes));
  await call(`projects/${id}/versions`, { parent: h.head.id, message: `Sửa ${file} trên web`, meta: h.head.meta, files: { ...h.head.files, [file]: hash } });
  heads.delete(id);
  emit('sync', await syncStatus(path));
  return null;
}

const ME = { current: null as null | Record<string, any> };
async function me() {
  const m = await get<{ id: string; name: string; email: string | null; avatarUrl: string | null; provider?: string }>('me');
  ME.current = { id: m.id, name: m.name, email: m.email, avatarUrl: m.avatarUrl, provider: m.provider ?? 'github' };
  return ME.current;
}

async function comments(path: string, file?: string | null) {
  const r = await get<{ comments: Array<Record<string, any>> }>(`projects/${idOf(path)}/comments`);
  const all: Array<Record<string, any>> = r.comments.map((c) => ({ mentions: [], ...c }));
  return file ? all.filter((c) => c.path === file) : all;
}

const handlers: Record<string, (a: Args) => unknown> = {
  account_state: async () => {
    try { return { onboarded: true, account: await me(), server: location.origin }; }
    catch (e) { if (e instanceof Unauthorized) return { onboarded: true, account: null, server: location.origin }; throw e; }
  },
  account_refresh: () => me().catch(() => null),
  account_finish_onboarding: () => handlers.account_state({}),
  account_login: ({ provider }) => { location.href = `/app/auth/${provider}`; return new Promise(() => {}); },
  account_cancel_login: () => null,
  account_logout: async () => { await fetch('/app/auth/logout', { method: 'POST', headers: { 'x-officellm': '1' } }); location.href = '/app/'; },
  reset_settings: () => handlers.account_state({}),
  set_language: () => null,

  list_recent: async () => {
    const r = await get<{ projects: Array<{ id: string; name: string; kind: string; updatedAt: number }> }>('projects').catch((e) => (e instanceof Unauthorized ? { projects: [] } : Promise.reject(e)));
    return r.projects.map((p) => ({ path: pathOf(p.id), name: p.name, kind: p.kind, llm: '', opened: p.updatedAt, exists: true, hasPdf: p.kind !== 'slides' && p.kind !== 'reels' }));
  },
  remove_recent: () => null,
  sync_cloud_list: () => [],
  sync_clone: ({ id }) => pathOf(id),
  sync_accept: async ({ token }) => pathOf((await call<{ id: string }>('invites/accept', { token })).id),
  sync_invite_preview: ({ token }) => get(`invites/${encodeURIComponent(token)}`),
  package_adopt: ({ path }) => path,
  package_pending: () => [],
  pending_links: () => [],
  open_project: async ({ path }) => manifestOf(await head(idOf(path), true)),
  suggest_extensions: () => [],

  read_tex_files: async ({ path }) => {
    const id = idOf(path);
    const h = await head(id);
    const entries = Object.entries(h.head?.files ?? {}).filter(([f]) => TEXT.test(f));
    return Promise.all(entries.map(async ([file, hash]) => ({ file, text: await text(id, hash) })));
  },
  read_source: async ({ path, file }) => {
    const id = idOf(path);
    const hash = (await head(id)).head?.files[file];
    if (!hash) throw new Error('not_found');
    return text(id, hash);
  },
  write_source: ({ path, file, text: body }) => writeSource(path, file, body),
  read_pdf: async ({ path }) => {
    const id = idOf(path);
    const b = await getBuild(id);
    if (!b || b.kind !== 'pdf') throw new Error('no_pdf');
    return (await send(`projects/${id}/build/file?v=${b.hash.slice(0, 12)}`)).arrayBuffer();
  },
  file_info: () => [],
  inspect_paths: () => [],
  watch_project: async ({ path }) => buildState(path, await getBuild(idOf(path))),
  unwatch_project: () => null,
  build_now: async ({ path }) => { emit('build', buildState(path, await getBuild(idOf(path)))); return null; },

  detect_llms: () => [],
  detect_llm: ({ id }) => ({ id, name: id, available: false, supported: false, path: '', version: '', hint: DESKTOP_ONLY }),
  chat_running: () => [],
  read_history: () => [],
  agent_sessions: () => [],
  conversation_session: () => null,
  agents_list: () => [],
  agent_commands: () => [],
  skills_list: () => [],
  plugins_list: () => [],
  plugins_contributions: () => ({ menus: [], commands: [], panels: [], untrusted: [] }),
  study_list: () => [],
  learn_sources: () => [],
  learn_questions: () => [],
  history_list: () => [],
  list_templates: () => [],
  list_doc_types: () => [],
  dev_errors: () => [],
  dev_report_error: () => null,
  dev_clear_errors: () => null,
  ui_ready: () => true,
  app_update_info: () => ({}),
  app_update_check: () => null,

  sync_status: ({ path }) => syncStatus(path),
  sync_watch: () => null,
  sync_poke: () => null,
  sync_focus: () => null,
  sync_now: ({ path }) => { heads.delete(idOf(path)); return syncStatus(path); },
  sync_people: () => [],
  sync_seen: ({ id }) => call(`projects/${id}/seen`).catch(() => null),
  sync_comments: ({ path, file }) => comments(path, file),
  sync_comment_add: ({ path, file, line, quote, body }) => call(`projects/${idOf(path)}/comments`, { path: file, line, quote, body }),
  sync_comment_reply: ({ path, parent, body }) => call(`projects/${idOf(path)}/comments`, { parentId: parent, body }),
  sync_comment_edit: ({ path, comment, body, resolved }) =>
    call(`projects/${idOf(path)}/comments/${comment}`, { ...(body != null ? { body } : {}), ...(resolved != null ? { resolved } : {}) }, 'PATCH'),
  sync_comment_delete: ({ path, comment }) => del(`projects/${idOf(path)}/comments/${comment}`),
  sync_comment_react: ({ path, comment, emoji }) => call(`projects/${idOf(path)}/comments/${comment}/reactions`, { emoji }),
  sync_members: ({ path }) => get(`projects/${idOf(path)}/members`),
  sync_set_role: async ({ path, user, role }) => { await call(`projects/${idOf(path)}/members/${user}`, { role }, 'PATCH'); return get(`projects/${idOf(path)}/members`); },
  sync_remove_member: async ({ path, user }) => { await del(`projects/${idOf(path)}/members/${user}`); return get(`projects/${idOf(path)}/members`); },
  sync_invite: async ({ path, role }) => {
    const r = await call<{ id?: string; token: string; role: Role; expiresAt: number }>(`projects/${idOf(path)}/invites`, { role });
    return { id: r.id ?? r.token, token: r.token, role: r.role, expiresAt: r.expiresAt };
  },
  sync_invites: ({ path }) => get<{ invites: unknown[] }>(`projects/${idOf(path)}/invites`).then((r) => r.invites),
  sync_revoke_invite: async ({ path, invite }) => { await del(`projects/${idOf(path)}/invites/${invite}`); return handlers.sync_invites({ path }); },
  sync_invitee: ({ path, email }) => get(`projects/${idOf(path)}/invitee?email=${encodeURIComponent(email)}`),
  sync_invite_email: ({ path, email, role }) => call(`projects/${idOf(path)}/invites/email`, { email, role }),
  sync_events: ({ path, before, kind, limit }) => {
    const q = new URLSearchParams({ limit: String(limit ?? 40) });
    if (before) q.set('before', String(before));
    if (kind) q.set('kind', kind);
    return get(`projects/${idOf(path)}/events?${q}`);
  },
  sync_link_share: async ({ path }) => {
    const id = idOf(path);
    const [s, build] = await Promise.all([get<Record<string, any>>(`projects/${id}/share`), getBuild(id)]);
    return { enabled: false, token: null, url: null, createdAt: null, ...s, build };
  },
  sync_set_link_share: async ({ path, on }) => {
    const id = idOf(path);
    await send(`projects/${id}/share`, { method: on ? 'POST' : 'DELETE' });
    return handlers.sync_link_share({ path });
  },
  sync_notifications: () => get('notifications').catch(() => ({ unread: 0, items: [] })),
  sync_notifications_read: ({ ids }) => call('notifications/read', { ids: ids ?? undefined }).then(() => null),
  sync_notify_prefs: () => ({ email: false, mailer: false }),
};

export async function invoke<T>(cmd: string, args: Args = {}): Promise<T> {
  const h = handlers[cmd];
  if (!h) throw new Error(DESKTOP_ONLY);
  return (await h(args)) as T;
}

export const convertFileSrc = (path: string) => path;
export const isTauri = () => false;
