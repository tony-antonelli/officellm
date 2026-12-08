export type Me = { id: string; name: string; email: string | null; avatarUrl: string | null };

export type Project = {
  id: string;
  name: string;
  kind: string;
  role: 'owner' | 'editor' | 'commenter' | 'viewer';
  owner: string;
  unread: boolean;
  updatedAt: number;
};

export class Unauthorized extends Error {}

async function call<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('x-officellm', '1');
  const r = await fetch(`/app/api/v1/${path}`, { ...init, headers, cache: 'no-store' });
  if (r.status === 401) throw new Unauthorized();
  if (!r.ok) throw new Error(String(r.status));
  return r.json() as Promise<T>;
}

export const getMe = () => call<Me>('me');

export const listProjects = () => call<{ projects: Project[] }>('projects').then((r) => r.projects);

export const loginUrl = (provider: 'google' | 'github') => `/app/auth/${provider}`;

export async function logout() {
  await fetch('/app/auth/logout', { method: 'POST', headers: { 'x-officellm': '1' } });
}
