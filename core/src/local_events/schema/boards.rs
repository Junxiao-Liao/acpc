use crate::db::MigrationStep;

const CREATE_BOARDS: &str = "CREATE TABLE IF NOT EXISTS boards (
    board_id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    name TEXT NOT NULL,
    lead_read_up_to INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    UNIQUE (session_id, name),
    FOREIGN KEY (session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
)";

const CREATE_BOARD_MEMBERS: &str = "CREATE TABLE IF NOT EXISTS board_members (
    handle TEXT PRIMARY KEY NOT NULL,
    board_id TEXT NOT NULL,
    read_up_to INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (handle) REFERENCES subagent_assignments (handle) ON DELETE CASCADE,
    FOREIGN KEY (board_id) REFERENCES boards (board_id) ON DELETE CASCADE
)";

const CREATE_BOARD_MEMBERS_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS board_members_board_idx ON board_members (board_id)";

const CREATE_BOARD_POSTS: &str = "CREATE TABLE IF NOT EXISTS board_posts (
    board_id TEXT NOT NULL,
    number INTEGER NOT NULL CHECK (number > 0),
    author TEXT NOT NULL,
    text TEXT NOT NULL,
    posted_at_ms INTEGER NOT NULL,
    PRIMARY KEY (board_id, number),
    FOREIGN KEY (board_id) REFERENCES boards (board_id) ON DELETE CASCADE
)";

const CREATE_BOARD_POST_RECIPIENTS: &str = "CREATE TABLE IF NOT EXISTS board_post_recipients (
    board_id TEXT NOT NULL,
    number INTEGER NOT NULL,
    member TEXT NOT NULL,
    pushed INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (board_id, number, member),
    FOREIGN KEY (board_id, number) REFERENCES board_posts (board_id, number) ON DELETE CASCADE
)";

pub(super) const MIGRATE_V14_TO_V15: MigrationStep = MigrationStep {
    from_version: 14,
    ddl: &[
        CREATE_BOARDS,
        CREATE_BOARD_MEMBERS,
        CREATE_BOARD_MEMBERS_INDEX,
        CREATE_BOARD_POSTS,
        CREATE_BOARD_POST_RECIPIENTS,
    ],
    legacy_columns: &[],
    backfills: &[],
};
