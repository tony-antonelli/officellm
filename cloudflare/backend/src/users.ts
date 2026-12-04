import type { Bindings, User } from './env';
import type { Profile, ProviderId } from './providers';

type UserRow = {
  id: string;
  name: string;
  email: string | null;
  avatar_url: string | null;
  created_at: number;
};

export const toUser = (r: UserRow): User => ({
  id: r.id,
  name: r.name,
  email: r.email,
  avatarUrl: r.avatar_url,
  createdAt: r.created_at,
});

const USER_COLUMNS = 'u.id, u.name, u.email, u.avatar_url, u.created_at';

export async function findUser(env: Bindings, id: string): Promise<User | null> {
  const r = await env.DB.prepare(`SELECT ${USER_COLUMNS} FROM users u WHERE u.id = ?`).bind(id).first<UserRow>();
  return r ? toUser(r) : null;
}

export async function upsertFromProfile(env: Bindings, provider: ProviderId, p: Profile): Promise<User> {
  const now = Date.now();
  const linked = await env.DB.prepare(
    `SELECT ${USER_COLUMNS} FROM identities i JOIN users u ON u.id = i.user_id WHERE i.provider = ? AND i.subject = ?`,
  ).bind(provider, p.subject).first<UserRow>();

  if (linked) {
    await env.DB.batch([
      env.DB.prepare('UPDATE users SET avatar_url = COALESCE(?, avatar_url), email = COALESCE(email, ?), updated_at = ? WHERE id = ?')
        .bind(p.avatarUrl, p.emailVerified ? p.email : null, now, linked.id),
      env.DB.prepare('UPDATE identities SET email = ? WHERE provider = ? AND subject = ?').bind(p.email, provider, p.subject),
    ]);
    return (await findUser(env, linked.id))!;
  }

  const sameEmail = p.email && p.emailVerified
    ? await env.DB.prepare(`SELECT ${USER_COLUMNS} FROM users u WHERE u.email = ? ORDER BY u.created_at LIMIT 1`).bind(p.email).first<UserRow>()
    : null;

  const id = sameEmail?.id ?? crypto.randomUUID();
  const stmts = [];
  if (!sameEmail) {
    stmts.push(env.DB.prepare('INSERT INTO users (id, name, email, avatar_url, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)')
      .bind(id, p.name, p.emailVerified ? p.email : null, p.avatarUrl, now, now));
  }
  stmts.push(env.DB.prepare('INSERT INTO identities (provider, subject, user_id, email, created_at) VALUES (?, ?, ?, ?, ?)')
    .bind(provider, p.subject, id, p.email, now));
  await env.DB.batch(stmts);
  return (await findUser(env, id))!;
}

export async function identitiesOf(env: Bindings, userId: string) {
  const r = await env.DB.prepare('SELECT provider, email FROM identities WHERE user_id = ? ORDER BY created_at')
    .bind(userId).all<{ provider: string; email: string | null }>();
  return r.results;
}
