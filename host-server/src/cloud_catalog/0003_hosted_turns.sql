CREATE TABLE IF NOT EXISTS chat_turn_index (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    start_seq INTEGER NOT NULL,
    end_seq INTEGER NOT NULL,
    answer_seq INTEGER NOT NULL,
    harness TEXT,
    model TEXT,
    native_session_id TEXT,
    index_version INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id, turn_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS chat_turn_index_owner_chat_end
ON chat_turn_index (owner, chat_id, end_seq DESC);

CREATE TABLE IF NOT EXISTS chat_turn_index_state (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    head INTEGER NOT NULL,
    index_hash TEXT NOT NULL,
    index_version INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_turn_bindings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    PRIMARY KEY (owner, chat_id, seq),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);


CREATE TABLE IF NOT EXISTS chat_switch_bindings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_context_summaries (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    covered_seq INTEGER NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    revision_hash TEXT NOT NULL,
    summary_version INTEGER NOT NULL,
    summary TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_prompt_attempts (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    status TEXT NOT NULL,
    turn_id TEXT,
    evidence_id TEXT,
    text TEXT,
    head INTEGER,
    error TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id, request_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS chat_creation_requests (
    owner TEXT NOT NULL,
    request_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    PRIMARY KEY(owner, request_id),
    FOREIGN KEY(owner, chat_id) REFERENCES chats(owner, id)
);
