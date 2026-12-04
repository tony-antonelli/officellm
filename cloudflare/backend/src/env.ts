export type Bindings = {
  DB: D1Database;
  KV: KVNamespace;
  BUCKET: R2Bucket;
  ROOMS: DurableObjectNamespace;
  PUBLIC_URL?: string;
  SESSION_DAYS?: string;
  MAX_UPLOAD_MB?: string;
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_CLIENT_SECRET?: string;
  GITHUB_CLIENT_ID?: string;
  GITHUB_CLIENT_SECRET?: string;
  ADMIN_TOKEN?: string;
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
