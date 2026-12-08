CREATE TABLE IF NOT EXISTS chat_projects (
    owner TEXT NOT NULL,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    instructions TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, id)
);

CREATE TABLE IF NOT EXISTS chats (
    owner TEXT NOT NULL,
    id TEXT NOT NULL,
    project_id TEXT,
    title TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id)
);

CREATE INDEX IF NOT EXISTS chat_projects_owner_created
ON chat_projects (owner, created_at_ms DESC, id DESC);

CREATE INDEX IF NOT EXISTS chats_owner_created
ON chats (owner, created_at_ms DESC, id DESC);
