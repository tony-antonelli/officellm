export type ShareInfo = {
  name: string;
  kind: string;
  updatedAt: number;
  build: { kind: 'pdf' | 'html'; hash: string; size: number; builtAt: number } | null;
};

export async function loadShare(token: string): Promise<ShareInfo | null> {
  const r = await fetch(`/s/${token}/api`, { cache: 'no-store' });
  if (r.status === 404) return null;
  if (!r.ok) throw new Error(String(r.status));
  return r.json();
}

export const fileUrl = (token: string, hash?: string) => `/s/${token}/file${hash ? `?v=${hash.slice(0, 12)}` : ''}`;

export const presentUrl = (src: string) => `${src}${src.includes('?') ? '&' : '?'}present=1`;

export async function openRemote(token: string): Promise<{ host: string; url: string; socket: string }> {
  const r = await fetch(`/s/${token}/remote`, { method: 'POST' });
  if (!r.ok) throw new Error(String(r.status));
  return r.json();
}

export const appLink = (token: string) => `officellm://share?token=${encodeURIComponent(token)}`;
