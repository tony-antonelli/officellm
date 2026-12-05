ALTER TABLE market_templates ADD COLUMN languages TEXT NOT NULL DEFAULT '[]';

CREATE TABLE market_template_locales (
  template_id TEXT NOT NULL REFERENCES market_templates (id) ON DELETE CASCADE,
  lang TEXT NOT NULL,
  title TEXT NOT NULL,
  summary TEXT NOT NULL,
  version TEXT NOT NULL,
  size INTEGER NOT NULL,
  files INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  object_key TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (template_id, lang)
);
