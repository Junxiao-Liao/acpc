use crate::db::{LegacyColumn, MigrationStep};

const COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "subagent_assignments",
        column: "failure_class",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN failure_class TEXT",
    },
    LegacyColumn {
        table: "subagent_assignments",
        column: "failure_kind",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN failure_kind TEXT CHECK (
            failure_kind IN (
                'cancelled', 'timed_out', 'context_full', 'history_not_saved', 'harness_lost',
                'start_refused', 'sign_in_needed', 'model_unavailable', 'limit_reached', 'failed'
            )
        )",
    },
];

const NAME_THE_KIND: &str = "UPDATE subagent_assignments
SET failure_kind = CASE
    WHEN status = 'orphaned' THEN 'harness_lost'
    WHEN failure_class IN ('oom', 'transport_eof') THEN 'harness_lost'
    WHEN failure_class = 'timeout' THEN 'timed_out'
    WHEN failure_class = 'cancelled' THEN 'cancelled'
    ELSE 'failed'
END
WHERE failure_class IS NOT NULL";

pub(super) const MIGRATE_V13_TO_V14: MigrationStep = MigrationStep {
    from_version: 13,
    ddl: &[],
    legacy_columns: COLUMNS,
    backfills: &[
        NAME_THE_KIND,
        "ALTER TABLE subagent_assignments DROP COLUMN failure_class",
    ],
};
