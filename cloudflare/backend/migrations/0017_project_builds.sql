CREATE TABLE project_builds (
  project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  hash TEXT NOT NULL,
  size INTEGER NOT NULL,
  built_at INTEGER NOT NULL,
  built_by TEXT
);

INSERT INTO project_builds (project_id, kind, hash, size, built_at, built_by)
SELECT project_id, build_kind, build_hash, build_size, built_at, created_by FROM project_shares WHERE build_hash IS NOT NULL;
