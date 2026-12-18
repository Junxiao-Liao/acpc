CREATE TABLE IF NOT EXISTS chat_control_preferences (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    effort TEXT,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS hosted_effort_options (
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    options TEXT NOT NULL,
    current_value TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness, model)
);
