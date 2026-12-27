use crate::db::MigrationStep;

const CREATE_SUBAGENT_TOOL_RIGHTS: &str = "CREATE TABLE IF NOT EXISTS subagent_tool_rights (
    handle TEXT NOT NULL,
    effect TEXT NOT NULL CHECK (effect IN ('allow', 'deny')),
    tool TEXT NOT NULL,
    PRIMARY KEY (handle, effect, tool),
    FOREIGN KEY (handle) REFERENCES subagent_assignments (handle) ON DELETE CASCADE
)";

pub(super) const MIGRATE_V9_TO_V10: MigrationStep = MigrationStep {
    from_version: 9,
    ddl: &[CREATE_SUBAGENT_TOOL_RIGHTS],
    legacy_columns: &[],
    backfills: &[],
};
