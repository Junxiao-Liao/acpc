use crate::db::MigrationStep;

const CREATE_STATISTICS_TABLE: &str = "ANALYZE local_settings";

const FORGET_MEASURED_STATISTICS: &str = "DELETE FROM sqlite_stat1";

const DESCRIBE_TYPICAL_EVENTS: &str = "INSERT INTO sqlite_stat1 (tbl, idx, stat) VALUES
    ('session_events', 'sqlite_autoindex_session_events_1', '100000 1000 1'),
    ('session_events', 'session_events_session_kind_seq', '100000 1000 100 1')";

pub(super) const MIGRATE_V7_TO_V8: MigrationStep = MigrationStep {
    from_version: 7,
    ddl: &[],
    legacy_columns: &[],
    backfills: &[
        CREATE_STATISTICS_TABLE,
        FORGET_MEASURED_STATISTICS,
        DESCRIBE_TYPICAL_EVENTS,
    ],
};
