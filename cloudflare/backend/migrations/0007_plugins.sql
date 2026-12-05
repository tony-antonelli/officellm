CREATE TABLE market_plugins (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  summary TEXT NOT NULL,
  description TEXT NOT NULL,
  version TEXT NOT NULL,
  tags TEXT NOT NULL DEFAULT '[]',
  languages TEXT NOT NULL DEFAULT '[]',
  author TEXT NOT NULL DEFAULT '',
  files INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE INDEX market_plugins_updated ON market_plugins (updated_at DESC);

CREATE TABLE market_plugin_archives (
  plugin_id TEXT NOT NULL,
  platform TEXT NOT NULL,
  version TEXT NOT NULL,
  size INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  object_key TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (plugin_id, platform)
);
