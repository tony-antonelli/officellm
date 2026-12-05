CREATE TABLE app_releases (
  id TEXT PRIMARY KEY,
  channel TEXT NOT NULL,
  version TEXT NOT NULL,
  target TEXT NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  signature TEXT NOT NULL,
  file_name TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  size INTEGER NOT NULL,
  object_key TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL,
  UNIQUE (channel, version, target)
);

CREATE INDEX app_releases_target ON app_releases (channel, target, created_at DESC);
