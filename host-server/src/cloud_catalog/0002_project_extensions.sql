CREATE TABLE IF NOT EXISTS project_defaults (
    owner TEXT NOT NULL,
    project_id TEXT NOT NULL,
    default_harness TEXT,
    default_model TEXT,
    PRIMARY KEY (owner, project_id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_files (
    owner TEXT NOT NULL,
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, project_id, id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_settings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    active_harness TEXT NOT NULL,
    active_model TEXT,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_research_evidence (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    id TEXT NOT NULL,
    depth TEXT NOT NULL,
    topic TEXT NOT NULL,
    summary TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id, id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS project_files_owner_project
ON project_files (owner, project_id, created_at_ms DESC, id DESC);

CREATE INDEX IF NOT EXISTS chat_research_owner_chat
ON chat_research_evidence (owner, chat_id, created_at_ms DESC, id DESC);
