import type { Bindings } from './env';

export const SHARE_PREFIX = 'shr_';
export const SHARE_TOKEN = /^shr_[A-Za-z0-9_-]{16,64}$/;
export const BUILD_SANDBOX = "sandbox allow-scripts allow-popups; default-src 'none'; img-src data: blob:; media-src data: blob:; font-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'";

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

export const buildKey = (projectId: string) => `projects/${projectId}/share/build`;

export const shareKey = buildKey;

export const shareUrl = (env: Bindings, token: string) => `${env.SHARE_URL || 'https://officellm.vn'}/s/${token}`;

export const describeShare = (env: Bindings, s: ShareRow | null) => s
  ? { enabled: true, token: s.token, url: shareUrl(env, s.token), createdAt: s.created_at, build: s.build_hash ? { kind: s.build_kind, hash: s.build_hash, size: s.build_size, builtAt: s.built_at } : null }
  : { enabled: false, token: null, url: null, createdAt: null, build: null };

const SHARE_COLUMNS = 's.project_id, s.token, s.created_by, s.created_at, b.kind AS build_kind, b.hash AS build_hash, b.size AS build_size, b.built_at AS built_at';

export type BuildRow = { kind: string; hash: string; size: number; built_at: number };

export const describeBuild = (b: BuildRow | null) => b ? { kind: b.kind, hash: b.hash, size: b.size, builtAt: b.built_at } : null;

export const readBuild = (env: Bindings, projectId: string) =>
  env.DB.prepare('SELECT kind, hash, size, built_at FROM project_builds WHERE project_id = ?').bind(projectId).first<BuildRow>();

export const readShare = (env: Bindings, projectId: string) =>
  env.DB.prepare(`SELECT ${SHARE_COLUMNS} FROM project_shares s LEFT JOIN project_builds b ON b.project_id = s.project_id WHERE s.project_id = ?`)
    .bind(projectId).first<ShareRow>();

export const shareByToken = (env: Bindings, token: string) =>
  env.DB.prepare(
    `SELECT ${SHARE_COLUMNS}, p.name AS name, p.kind AS kind, p.updated_at AS updated_at FROM project_shares s JOIN projects p ON p.id = s.project_id LEFT JOIN project_builds b ON b.project_id = s.project_id WHERE s.token = ?`,
  ).bind(token).first<ShareRow & { name: string; kind: string; updated_at: number }>();
