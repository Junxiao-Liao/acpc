use crate::db::{LegacyColumn, MigrationStep};

pub(super) const MIGRATE_V11_TO_V12: MigrationStep = MigrationStep {
    from_version: 11,
    ddl: &[],
    legacy_columns: &[
        LegacyColumn {
            table: "tier_candidates",
            column: "note",
            alteration: "ALTER TABLE tier_candidates ADD COLUMN note TEXT NOT NULL DEFAULT ''",
        },
        LegacyColumn {
            table: "fusion_profile_candidates",
            column: "note",
            alteration: "ALTER TABLE fusion_profile_candidates ADD COLUMN note TEXT NOT NULL DEFAULT ''",
        },
    ],
    backfills: &[],
};
