CREATE TABLE project_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  at INTEGER NOT NULL,
  actor_id TEXT,
  actor_name TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL,
  target TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL DEFAULT '',
  version_id TEXT,
  detail TEXT NOT NULL DEFAULT '{}'
);

CREATE INDEX project_events_project ON project_events (project_id, id DESC);

CREATE TRIGGER project_events_no_update BEFORE UPDATE ON project_events
BEGIN
  SELECT RAISE(ABORT, 'project_events is append-only');
END;
