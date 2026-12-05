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
