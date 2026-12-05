CREATE TABLE app_bundles (
  id TEXT PRIMARY KEY,
  channel TEXT NOT NULL,
  version TEXT NOT NULL,
  app_version TEXT NOT NULL DEFAULT '*',
  message TEXT NOT NULL DEFAULT '',
  sha256 TEXT NOT NULL,
  size INTEGER NOT NULL,
  files INTEGER NOT NULL DEFAULT 0,
  object_key TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  force INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  UNIQUE (channel, version)
);

CREATE INDEX app_bundles_channel ON app_bundles (channel, created_at DESC);

CREATE TABLE bundle_channels (
  channel TEXT PRIMARY KEY,
  active_id TEXT,
  updated_at INTEGER NOT NULL
);

CREATE TABLE bundle_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  channel TEXT NOT NULL,
  action TEXT NOT NULL,
  bundle_id TEXT,
  detail TEXT NOT NULL DEFAULT '',
  at INTEGER NOT NULL
);

CREATE INDEX bundle_events_channel ON bundle_events (channel, at DESC);
