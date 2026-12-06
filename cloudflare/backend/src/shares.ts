import type { Bindings } from './env';

export const SHARE_PREFIX = 'shr_';
export const SHARE_TOKEN = /^shr_[A-Za-z0-9_-]{16,64}$/;
export const BUILD_TYPES: Record<string, string> = { pdf: 'application/pdf', html: 'text/html; charset=utf-8' };

export type ShareRow = {
  project_id: string;
  token: string;
  created_by: string;
  created_at: number;
  build_kind: string | null;
  build_hash: string | null;
  build_size: number | null;
  built_at: number | null;
};

export const shareKey = (projectId: string) => `projects/${projectId}/share/build`;

export const shareUrl = (env: Bindings, token: string) => `${env.SHARE_URL || 'https://officellm.vn'}/s/${token}`;

export const describeShare = (env: Bindings, s: ShareRow | null) => s
  ? { enabled: true, token: s.token, url: shareUrl(env, s.token), createdAt: s.created_at, build: s.build_hash ? { kind: s.build_kind, hash: s.build_hash, size: s.build_size, builtAt: s.built_at } : null }
  : { enabled: false, token: null, url: null, createdAt: null, build: null };

export const readShare = (env: Bindings, projectId: string) =>
  env.DB.prepare('SELECT * FROM project_shares WHERE project_id = ?').bind(projectId).first<ShareRow>();

export const shareByToken = (env: Bindings, token: string) =>
  env.DB.prepare(
    'SELECT s.*, p.name AS name, p.kind AS kind, p.updated_at AS updated_at FROM project_shares s JOIN projects p ON p.id = s.project_id WHERE s.token = ?',
  ).bind(token).first<ShareRow & { name: string; kind: string; updated_at: number }>();
