CREATE TABLE project_shares (
  project_id TEXT PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
  token TEXT NOT NULL UNIQUE,
  created_by TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  build_kind TEXT,
  build_hash TEXT,
  build_size INTEGER,
  built_at INTEGER
);
