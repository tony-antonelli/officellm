import type { Bindings } from '../src/env';

const MB = 1024 * 1024;
export const DEFAULT_PROJECT_MB = 200;
export const DEFAULT_RESOURCE_MB = 100;

export type Limits = { plan: string | null; projectBytes: number; resourceBytes: number; fileBytes: number };

export const maxUpload = (env: Bindings) => {
  const n = Number(env.MAX_UPLOAD_MB);
  return (Number.isFinite(n) && n > 0 ? n : 100) * MB;
};

export async function limitsFor(env: Bindings, userId: string): Promise<Limits> {
  const row = await env.DB.prepare(
    `SELECT plan, project_mb FROM plans WHERE email IN (
       SELECT lower(email) FROM users WHERE id = ?1 AND email IS NOT NULL
       UNION SELECT lower(email) FROM identities WHERE user_id = ?1 AND email IS NOT NULL
     ) ORDER BY project_mb DESC LIMIT 1`,
  ).bind(userId).first<{ plan: string; project_mb: number }>().catch(() => null);
  const project = row && row.project_mb > 0 ? row.project_mb : DEFAULT_PROJECT_MB;
  const resource = row && row.project_mb > 0 ? row.project_mb : DEFAULT_RESOURCE_MB;
  return { plan: row?.plan ?? null, projectBytes: project * MB, resourceBytes: resource * MB, fileBytes: maxUpload(env) };
}
