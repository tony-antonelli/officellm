CREATE TABLE agents (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    runtime TEXT,
    instructions TEXT NOT NULL,
    skills TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);

CREATE TABLE agent_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    project TEXT NOT NULL,
    conversation TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    runtime TEXT NOT NULL,
    host TEXT NOT NULL,
    runtime_session TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    UNIQUE (project, conversation)
);

CREATE INDEX agent_sessions_project ON agent_sessions (project, updated_at DESC);
