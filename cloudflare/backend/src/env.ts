export type Bindings = {
  DB: D1Database;
  KV: KVNamespace;
  BUCKET: R2Bucket;
  ROOMS: DurableObjectNamespace;
  REMOTES: DurableObjectNamespace;
  SHARE_REMOTES: RateLimit;
  DEVICES: DurableObjectNamespace;
  PUBLIC_URL?: string;
  SHARE_URL?: string;
  WEB_URL?: string;
  WEB_DEV_ORIGINS?: string;
  SESSION_DAYS?: string;
  MAX_UPLOAD_MB?: string;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_CLIENT_SECRET?: string;
  GITHUB_CLIENT_ID?: string;
  GITHUB_CLIENT_SECRET?: string;
  ADMIN_TOKEN?: string;
  RESEND_API_KEY?: string;
  RESEND_FROM?: string;
  FREE_ROUTER_URL?: string;
  FREE_ROUTER_KEY?: string;
  FREE_ROUTER_MODEL?: string;
  FREE_PER_MINUTE?: string;
  FREE_PER_DAY?: string;
  RUNTIME?: Fetcher;
  AGENT_API_KEY?: string;
  AGENT_API_URL?: string;
  AGENT_MODEL?: string;
};

export type User = {
  id: string;
  name: string;
  email: string | null;
  avatarUrl: string | null;
  createdAt: number;
};

export type Variables = {
  user: User;
  sessionId: string;
};

export type AppEnv = { Bindings: Bindings; Variables: Variables };
