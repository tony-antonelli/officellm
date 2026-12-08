export type Role = 'owner' | 'editor' | 'commenter' | 'viewer';

export type Me = { id: string; name: string; email: string | null; avatarUrl: string | null };

export type Project = {
  id: string;
  name: string;
  kind: string;
  role: Role;
  owner: string;
  unread: boolean;
  updatedAt: number;
};

export type ProjectInfo = { id: string; name: string; kind: string; role: Role; head: string | null; createdAt: number; updatedAt: number };

export type Head = {
  project: ProjectInfo;
  head: { id: string; message: string; createdAt: number; author: { id: string; name: string } | null; files: Record<string, string> } | null;
};

export type Build = { kind: 'pdf' | 'html'; hash: string; size: number; builtAt: number };

export type Comment = {
  id: string;
  author: { id: string; name: string };
  parentId: string | null;
  path: string;
  line: number;
  quote: string;
  body: string;
  reactions: { emoji: string; count: number; mine: boolean }[];
  resolved: boolean;
  createdAt: number;
  updatedAt: number;
};

export type Member = { id: string; name: string; email: string | null; avatarUrl: string | null; role: Role; addedAt: number };

export type Invite = {
  id: string;
  role: Role;
  uses: number;
  createdBy: string;
  createdAt: number;
  expiresAt: number;
  expired: boolean;
  email: string | null;
  acceptedAt: number | null;
  inviteeName: string | null;
};

export type Share = { enabled: boolean; token: string | null; url: string | null };

export type Provider = 'google' | 'github';

export class Unauthorized extends Error {}

export class ApiError extends Error {
  constructor(public status: number, public code: string) {
    super(code);
  }
}

const RANK: Record<Role, number> = { viewer: 0, commenter: 1, editor: 2, owner: 3 };

export const can = (role: Role, need: Role) => RANK[role] >= RANK[need];

const base = (path: string) => `/app/api/v1/${path}`;

async function send(path: string, init: RequestInit = {}) {
  const headers = new Headers(init.headers);
  headers.set('x-officellm', '1');
  if (init.body && typeof init.body === 'string') headers.set('content-type', 'application/json');
  const r = await fetch(base(path), { ...init, headers, cache: 'no-store' });
  if (r.status === 401) throw new Unauthorized();
  if (!r.ok) {
    const body = (await r.json().catch(() => ({}))) as { error?: string };
    throw new ApiError(r.status, body.error ?? String(r.status));
  }
  return r;
}

const json = <T>(path: string, init?: RequestInit) => send(path, init).then((r) => (r.status === 204 ? (null as T) : (r.json() as Promise<T>)));

const post = <T>(path: string, body?: unknown, method = 'POST') => json<T>(path, { method, body: body === undefined ? undefined : JSON.stringify(body) });

export const getMe = () => json<Me>('me');

export const listProjects = () => json<{ projects: Project[] }>('projects').then((r) => r.projects);

export const getHead = (id: string) => json<Head>(`projects/${id}/head`);

export const markSeen = (id: string) => post(`projects/${id}/seen`).catch(() => null);

export const getBuild = (id: string) => json<{ build: Build | null }>(`projects/${id}/build`).then((r) => r.build);

export const buildUrl = (id: string, hash: string) => base(`projects/${id}/build/file?v=${hash.slice(0, 12)}`);

export async function readBlob(id: string, hash: string): Promise<Uint8Array> {
  const r = await send(`projects/${id}/blobs/${hash}`);
  const stream = r.headers.get('x-blob-encoding') === 'gzip' ? r.body!.pipeThrough(new DecompressionStream('gzip')) : r.body!;
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

export const listComments = (id: string) => json<{ comments: Comment[] }>(`projects/${id}/comments`).then((r) => r.comments);

export const addComment = (id: string, c: { path?: string; line?: number; quote?: string; body: string; parentId?: string }) =>
  post<Comment>(`projects/${id}/comments`, c);

export const updateComment = (id: string, cid: string, patch: { body?: string; resolved?: boolean }) =>
  post<Comment>(`projects/${id}/comments/${cid}`, patch, 'PATCH');

export const deleteComment = (id: string, cid: string) => json<null>(`projects/${id}/comments/${cid}`, { method: 'DELETE' });

export const react = (id: string, cid: string, emoji: string) => post<Comment>(`projects/${id}/comments/${cid}/reactions`, { emoji });

export const listMembers = (id: string) => json<{ role: Role; members: Member[] }>(`projects/${id}/members`);

export const setMemberRole = (id: string, uid: string, role: Role) => post(`projects/${id}/members/${uid}`, { role }, 'PATCH');

export const removeMember = (id: string, uid: string) => json<null>(`projects/${id}/members/${uid}`, { method: 'DELETE' });

export const listInvites = (id: string) => json<{ invites: Invite[] }>(`projects/${id}/invites`).then((r) => r.invites);

export const createInviteLink = (id: string, role: Role) => post<{ token: string; role: Role; expiresAt: number }>(`projects/${id}/invites`, { role });

export const inviteByEmail = (id: string, email: string, role: Role) => post<{ mailed: boolean }>(`projects/${id}/invites/email`, { email, role });

export const revokeInvite = (id: string, iid: string) => json<null>(`projects/${id}/invites/${iid}`, { method: 'DELETE' });

export const acceptInvite = (token: string) => post<ProjectInfo>('invites/accept', { token });

export const getShare = (id: string) => json<Share>(`projects/${id}/share`);

export const setShare = (id: string, on: boolean) => json<Share>(`projects/${id}/share`, { method: on ? 'POST' : 'DELETE' });

export const loginUrl = (provider: Provider) => `/app/auth/${provider}`;

export const listProviders = () =>
  fetch('/app/auth/providers', { cache: 'no-store' })
    .then((r) => (r.ok ? (r.json() as Promise<{ providers: Provider[] }>) : { providers: [] }))
    .then((r) => r.providers)
    .catch((): Provider[] => []);

export async function logout() {
  await fetch('/app/auth/logout', { method: 'POST', headers: { 'x-officellm': '1' } });
}


export const inviteLink = (token: string) => `${location.origin}/app/invite?token=${encodeURIComponent(token)}`;

const MENTION = /@\[([^\]\n]{1,80})\]\((user|agent):([A-Za-z0-9_.:-]{1,80})\)/g;

export const plainBody = (body: string) => body.replace(MENTION, (_, name: string) => `@${name}`);
