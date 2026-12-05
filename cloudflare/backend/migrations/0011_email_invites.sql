ALTER TABLE project_invites ADD COLUMN email TEXT;
ALTER TABLE project_invites ADD COLUMN accepted_at INTEGER;

CREATE INDEX project_invites_email ON project_invites (email);
