ALTER TABLE project_comments ADD COLUMN parent_id TEXT;

CREATE INDEX project_comments_parent ON project_comments (parent_id);

CREATE TABLE comment_reactions (
  comment_id TEXT NOT NULL REFERENCES project_comments (id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  emoji TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (comment_id, user_id, emoji)
);

CREATE TABLE notifications (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  project_id TEXT REFERENCES projects (id) ON DELETE CASCADE,
  comment_id TEXT,
  actor_id TEXT,
  actor_name TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL,
  project_name TEXT NOT NULL DEFAULT '',
  path TEXT,
  excerpt TEXT NOT NULL DEFAULT '',
  read_at INTEGER,
  created_at INTEGER NOT NULL
);

CREATE INDEX notifications_user ON notifications (user_id, created_at DESC);

CREATE TABLE notify_prefs (
  user_id TEXT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
  email INTEGER NOT NULL DEFAULT 1,
  updated_at INTEGER NOT NULL
);
