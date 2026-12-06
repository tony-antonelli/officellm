import { projectsApi, syncApi } from './api/client';

const queued = new Map<string, string>();

export const queueFocus = (path: string, comment: string) => { queued.set(path, comment); };

export function takeFocus(path: string) {
  const c = queued.get(path);
  queued.delete(path);
  return c;
}

export async function localProject(cloudId: string) {
  const recents = (await projectsApi.listRecent()).filter((r) => r.exists);
  const found = await Promise.all(recents.map((r) => syncApi.status(r.path).then((s) => (s.cloudId === cloudId ? r.path : null)).catch(() => null)));
  return found.find((p) => p) ?? null;
}

export function parseCommentLink(url: string) {
  try {
    const u = new URL(url);
    const project = u.searchParams.get('project');
    const comment = u.searchParams.get('comment');
    return project && comment ? { project, comment } : null;
  } catch {
    return null;
  }
}

export function parseInviteLink(url: string) {
  try {
    const u = new URL(url);
    if (u.host !== 'invite' && !u.pathname.replace(/^\/+/, '').startsWith('invite')) return null;
    const token = u.searchParams.get('token');
    return token && /^inv_[A-Za-z0-9_-]{8,128}$/.test(token) ? token : null;
  } catch {
    return null;
  }
}

export function parseShareLink(url: string) {
  try {
    const u = new URL(url);
    if (u.host !== 'share' && !u.pathname.replace(/^\/+/, '').startsWith('share')) return null;
    const token = u.searchParams.get('token');
    return token && /^shr_[A-Za-z0-9_-]{16,64}$/.test(token) ? token : null;
  } catch {
    return null;
  }
}
