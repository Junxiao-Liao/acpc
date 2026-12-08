CREATE TABLE sessions (
    logical_session_id TEXT PRIMARY KEY NOT NULL,
    cwd TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE session_events (
    logical_session_id TEXT NOT NULL REFERENCES sessions(logical_session_id),
    seq INTEGER NOT NULL CHECK (seq > 0),
    payload TEXT NOT NULL,
    PRIMARY KEY (logical_session_id, seq)
) STRICT, WITHOUT ROWID;
PRAGMA user_version = 1;
