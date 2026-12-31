use crate::db::{LegacyColumn, MigrationStep};

const V7_LEGACY_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "subagent_assignments",
        column: "candidate",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN candidate TEXT",
    },
    LegacyColumn {
        table: "subagent_assignments",
        column: "elapsed_ms",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN elapsed_ms INTEGER",
    },
];

pub(super) const MIGRATE_V6_TO_V7: MigrationStep = MigrationStep {
    from_version: 6,
    ddl: &[],
    legacy_columns: V7_LEGACY_COLUMNS,
    backfills: &[],
};
