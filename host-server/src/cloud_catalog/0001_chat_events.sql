CREATE TABLE IF NOT EXISTS chat_events (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    payload TEXT NOT NULL,
    PRIMARY KEY (owner, chat_id, seq),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id)
);
