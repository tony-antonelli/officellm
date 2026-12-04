import type { Bindings } from './env';

export type ProviderId = 'google' | 'github';

export type Profile = {
  subject: string;
  email: string | null;
  emailVerified: boolean;
  name: string;
  avatarUrl: string | null;
};

type Provider = {
  configured: (env: Bindings) => boolean;
  authorizeUrl: (env: Bindings, redirectUri: string, state: string) => string;
  profile: (env: Bindings, code: string, redirectUri: string) => Promise<Profile>;
};

const USER_AGENT = 'OfficeLLM';

async function json<T>(res: Response, what: string): Promise<T> {
  if (!res.ok) throw new Error(`${what} failed with ${res.status}`);
  return (await res.json()) as T;
}

const google: Provider = {
  configured: (env) => Boolean(env.GOOGLE_CLIENT_ID && env.GOOGLE_CLIENT_SECRET),
  authorizeUrl: (env, redirectUri, state) => {
    const u = new URL('https://accounts.google.com/o/oauth2/v2/auth');
    u.search = new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID!,
      redirect_uri: redirectUri,
      response_type: 'code',
      scope: 'openid email profile',
      state,
      prompt: 'select_account',
    }).toString();
    return u.toString();
  },
  profile: async (env, code, redirectUri) => {
    const token = await json<{ access_token?: string }>(await fetch('https://oauth2.googleapis.com/token', {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        code,
        client_id: env.GOOGLE_CLIENT_ID!,
        client_secret: env.GOOGLE_CLIENT_SECRET!,
        redirect_uri: redirectUri,
        grant_type: 'authorization_code',
      }),
    }), 'google token exchange');
    if (!token.access_token) throw new Error('google returned no access token');
    const u = await json<{ sub: string; email?: string; email_verified?: boolean; name?: string; picture?: string }>(
      await fetch('https://openidconnect.googleapis.com/v1/userinfo', { headers: { authorization: `Bearer ${token.access_token}` } }),
      'google userinfo',
    );
    return {
      subject: u.sub,
      email: u.email ?? null,
      emailVerified: Boolean(u.email_verified),
      name: u.name || u.email || '',
      avatarUrl: u.picture ?? null,
    };
  },
};

const github: Provider = {
  configured: (env) => Boolean(env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET),
  authorizeUrl: (env, redirectUri, state) => {
    const u = new URL('https://github.com/login/oauth/authorize');
    u.search = new URLSearchParams({
      client_id: env.GITHUB_CLIENT_ID!,
      redirect_uri: redirectUri,
      scope: 'read:user user:email',
      state,
      allow_signup: 'true',
    }).toString();
    return u.toString();
  },
  profile: async (env, code, redirectUri) => {
    const token = await json<{ access_token?: string; error?: string }>(await fetch('https://github.com/login/oauth/access_token', {
      method: 'POST',
      headers: { accept: 'application/json', 'content-type': 'application/json', 'user-agent': USER_AGENT },
      body: JSON.stringify({
        client_id: env.GITHUB_CLIENT_ID,
        client_secret: env.GITHUB_CLIENT_SECRET,
        code,
        redirect_uri: redirectUri,
      }),
    }), 'github token exchange');
    if (!token.access_token) throw new Error(`github returned no access token${token.error ? `: ${token.error}` : ''}`);
    const headers = {
      authorization: `Bearer ${token.access_token}`,
      accept: 'application/vnd.github+json',
      'user-agent': USER_AGENT,
    };
    const u = await json<{ id: number; login: string; name?: string | null; avatar_url?: string; email?: string | null }>(
      await fetch('https://api.github.com/user', { headers }),
      'github user',
    );
    let email = u.email ?? null;
    let emailVerified = false;
    const res = await fetch('https://api.github.com/user/emails', { headers });
    if (res.ok) {
      const emails = (await res.json()) as { email: string; primary: boolean; verified: boolean }[];
      const primary = emails.find((e) => e.primary && e.verified) ?? emails.find((e) => e.verified);
      if (primary) {
        email = primary.email;
        emailVerified = true;
      }
    }
    return {
      subject: String(u.id),
      email,
      emailVerified,
      name: u.name || u.login,
      avatarUrl: u.avatar_url ?? null,
    };
  },
};

export const PROVIDERS: Record<ProviderId, Provider> = { google, github };

export const isProvider = (id: string): id is ProviderId => id in PROVIDERS;

export const configuredProviders = (env: Bindings) =>
  (Object.keys(PROVIDERS) as ProviderId[]).filter((id) => PROVIDERS[id].configured(env));
