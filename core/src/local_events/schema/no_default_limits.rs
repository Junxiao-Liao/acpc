use super::windows_folders::{SHORTEN_PROMPT_HISTORY_FOLDERS, SHORTEN_SESSION_FOLDERS};
use crate::db::MigrationStep;

const REMOVE_DEFAULT_TASK_TIMEOUT: &str = "UPDATE local_settings SET delegation_timeout_secs = 0
WHERE delegation_timeout_secs = 600";

const REMOVE_DEFAULT_HISTORY_LIMITS: &str = "UPDATE local_settings
SET storage_max_sessions = 0, storage_max_session_age_days = 0, storage_max_db_bytes = 0
WHERE storage_max_sessions = 200
    AND storage_max_session_age_days = 90
    AND storage_max_db_bytes = 536870912";

pub(super) const MIGRATE_V8_TO_V9: MigrationStep = MigrationStep {
    from_version: 8,
    ddl: &[],
    legacy_columns: &[],
    backfills: &[
        REMOVE_DEFAULT_TASK_TIMEOUT,
        REMOVE_DEFAULT_HISTORY_LIMITS,
        SHORTEN_SESSION_FOLDERS,
        SHORTEN_PROMPT_HISTORY_FOLDERS,
    ],
};
