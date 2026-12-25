use crate::db::{LegacyColumn, MigrationStep};

const CREATE_TIER_CANDIDATES: &str = "CREATE TABLE IF NOT EXISTS tier_candidates (
    tier TEXT NOT NULL CHECK (tier IN ('middle', 'worker')),
    position INTEGER NOT NULL,
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL DEFAULT '',
    effort TEXT NOT NULL DEFAULT '',
    intelligence INTEGER NOT NULL CHECK (intelligence BETWEEN 1 AND 10),
    PRIMARY KEY (tier, position),
    UNIQUE (tier, harness_id, model_id, effort),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_CONCURRENCY_LIMITS: &str = "CREATE TABLE IF NOT EXISTS concurrency_limits (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL DEFAULT '',
    max_concurrent INTEGER NOT NULL CHECK (max_concurrent > 0),
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const ASSIGNMENT_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "subagent_assignments",
        column: "model_id",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN model_id TEXT",
    },
    LegacyColumn {
        table: "subagent_assignments",
        column: "effort",
        alteration: "ALTER TABLE subagent_assignments ADD COLUMN effort TEXT",
    },
];

const SEED_MIDDLE_CANDIDATE: &str =
    "INSERT INTO tier_candidates (tier, position, harness_id, model_id, effort, intelligence)
SELECT 'middle', 0, settings.middle_harness_id, COALESCE(
    (
        SELECT preference.model_id FROM tier_model_preferences AS preference
        WHERE preference.tier = 'middle'
            AND preference.harness_id = settings.middle_harness_id
            AND lower(preference.model_id) <> 'default'
    ),
    CASE WHEN lower(settings.middle_model_id) = 'default' THEN NULL ELSE settings.middle_model_id END,
    ''
), '', 5
FROM local_settings AS settings
JOIN harnesses ON harnesses.harness_id = settings.middle_harness_id
WHERE settings.id = 1";

const SEED_WORKER_CANDIDATE: &str =
    "INSERT INTO tier_candidates (tier, position, harness_id, model_id, effort, intelligence)
SELECT 'worker', 0, settings.worker_harness_id, COALESCE(
    (
        SELECT preference.model_id FROM tier_model_preferences AS preference
        WHERE preference.tier = 'worker'
            AND preference.harness_id = settings.worker_harness_id
            AND lower(preference.model_id) <> 'default'
    ),
    CASE WHEN lower(settings.worker_model_id) = 'default' THEN NULL ELSE settings.worker_model_id END,
    ''
), '', 5
FROM local_settings AS settings
JOIN harnesses ON harnesses.harness_id = settings.worker_harness_id
WHERE settings.id = 1";

const SEED_CANDIDATE_EFFORT: &str = "UPDATE tier_candidates SET effort = COALESCE(
    (
        SELECT remembered.thought_level FROM tier_model_effort AS remembered
        WHERE remembered.tier = tier_candidates.tier
            AND remembered.harness_id = tier_candidates.harness_id
            AND remembered.model_id = tier_candidates.model_id
    ),
    (
        SELECT remembered.thought_level FROM tier_model_effort AS remembered
        WHERE remembered.tier = tier_candidates.tier
            AND remembered.harness_id = tier_candidates.harness_id
            AND remembered.model_id = ''
    ),
    ''
)";

const KEEP_OLD_LOCAL_SETTINGS: &str = "ALTER TABLE local_settings RENAME TO local_settings_v5";

const CREATE_LOCAL_SETTINGS: &str = "CREATE TABLE local_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    tier_mode TEXT NOT NULL DEFAULT 'solo',
    lead_harness_id TEXT,
    lead_model_id TEXT,
    allow_automated_workers INTEGER NOT NULL DEFAULT 0,
    layering_policy TEXT NOT NULL DEFAULT 'flexible',
    theme TEXT NOT NULL DEFAULT 'auto',
    approval_mode TEXT NOT NULL DEFAULT 'manual',
    handoff_summarize_harness_id TEXT,
    handoff_minimum_events INTEGER NOT NULL DEFAULT 0,
    bridge_origin TEXT,
    bridge_enabled INTEGER NOT NULL DEFAULT 0,
    delegation_timeout_secs INTEGER NOT NULL DEFAULT 600,
    delegation_include_session_brief INTEGER NOT NULL DEFAULT 1,
    storage_max_sessions INTEGER NOT NULL DEFAULT 200,
    storage_max_session_age_days INTEGER NOT NULL DEFAULT 90,
    storage_max_db_bytes INTEGER NOT NULL DEFAULT 536870912,
    storage_last_gc_ms INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (lead_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (handoff_summarize_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL
)";

const COPY_LOCAL_SETTINGS: &str = "INSERT INTO local_settings (
    id,
    tier_mode,
    lead_harness_id,
    lead_model_id,
    allow_automated_workers,
    layering_policy,
    theme,
    approval_mode,
    handoff_summarize_harness_id,
    handoff_minimum_events,
    bridge_origin,
    bridge_enabled,
    delegation_timeout_secs,
    delegation_include_session_brief,
    storage_max_sessions,
    storage_max_session_age_days,
    storage_max_db_bytes,
    storage_last_gc_ms
)
SELECT
    id,
    tier_mode,
    (SELECT harness_id FROM harnesses WHERE harness_id = lead_harness_id),
    lead_model_id,
    allow_automated_workers,
    layering_policy,
    theme,
    approval_mode,
    (SELECT harness_id FROM harnesses WHERE harness_id = handoff_summarize_harness_id),
    handoff_minimum_events,
    bridge_origin,
    bridge_enabled,
    delegation_timeout_secs,
    delegation_include_session_brief,
    storage_max_sessions,
    storage_max_session_age_days,
    storage_max_db_bytes,
    storage_last_gc_ms
FROM local_settings_v5";

const DROP_OLD_LOCAL_SETTINGS: &str = "DROP TABLE local_settings_v5";

const KEEP_OLD_FUSION_PROFILES: &str = "ALTER TABLE fusion_profiles RENAME TO fusion_profiles_v5";

const CREATE_FUSION_PROFILES: &str = "CREATE TABLE fusion_profiles (
    profile_name TEXT PRIMARY KEY NOT NULL,
    tier_mode TEXT NOT NULL,
    lead_harness_id TEXT NOT NULL,
    lead_model_id TEXT,
    layering_policy TEXT NOT NULL DEFAULT 'flexible',
    FOREIGN KEY (lead_harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const COPY_FUSION_PROFILES: &str = "INSERT INTO fusion_profiles (
    profile_name, tier_mode, lead_harness_id, lead_model_id, layering_policy
)
SELECT profile_name, tier_mode, lead_harness_id, lead_model_id, layering_policy
FROM fusion_profiles_v5
JOIN harnesses ON harnesses.harness_id = lead_harness_id";

const CREATE_FUSION_PROFILE_CANDIDATES: &str = "CREATE TABLE fusion_profile_candidates (
    profile_name TEXT NOT NULL,
    tier TEXT NOT NULL CHECK (tier IN ('middle', 'worker')),
    position INTEGER NOT NULL,
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL DEFAULT '',
    effort TEXT NOT NULL DEFAULT '',
    intelligence INTEGER NOT NULL CHECK (intelligence BETWEEN 1 AND 10),
    PRIMARY KEY (profile_name, tier, position),
    UNIQUE (profile_name, tier, harness_id, model_id, effort),
    FOREIGN KEY (profile_name) REFERENCES fusion_profiles (profile_name) ON DELETE CASCADE,
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const SEED_PROFILE_MIDDLE_CANDIDATES: &str = "INSERT INTO fusion_profile_candidates (
    profile_name, tier, position, harness_id, model_id, effort, intelligence
)
SELECT
    profile.profile_name,
    'middle',
    0,
    profile.middle_harness_id,
    CASE
        WHEN lower(profile.middle_model_id) = 'default' THEN ''
        ELSE COALESCE(profile.middle_model_id, '')
    END,
    '',
    5
FROM fusion_profiles_v5 AS profile
JOIN fusion_profiles ON fusion_profiles.profile_name = profile.profile_name
JOIN harnesses ON harnesses.harness_id = profile.middle_harness_id";

const SEED_PROFILE_WORKER_CANDIDATES: &str = "INSERT INTO fusion_profile_candidates (
    profile_name, tier, position, harness_id, model_id, effort, intelligence
)
SELECT
    profile.profile_name,
    'worker',
    0,
    profile.worker_harness_id,
    CASE
        WHEN lower(profile.worker_model_id) = 'default' THEN ''
        ELSE COALESCE(profile.worker_model_id, '')
    END,
    '',
    5
FROM fusion_profiles_v5 AS profile
JOIN fusion_profiles ON fusion_profiles.profile_name = profile.profile_name
JOIN harnesses ON harnesses.harness_id = profile.worker_harness_id";

const DROP_OLD_FUSION_PROFILES: &str = "DROP TABLE fusion_profiles_v5";

pub(super) const MIGRATE_V5_TO_V6: MigrationStep = MigrationStep {
    from_version: 5,
    ddl: &[CREATE_TIER_CANDIDATES, CREATE_CONCURRENCY_LIMITS],
    legacy_columns: ASSIGNMENT_COLUMNS,
    backfills: &[
        SEED_MIDDLE_CANDIDATE,
        SEED_WORKER_CANDIDATE,
        SEED_CANDIDATE_EFFORT,
        KEEP_OLD_LOCAL_SETTINGS,
        CREATE_LOCAL_SETTINGS,
        COPY_LOCAL_SETTINGS,
        DROP_OLD_LOCAL_SETTINGS,
        KEEP_OLD_FUSION_PROFILES,
        CREATE_FUSION_PROFILES,
        COPY_FUSION_PROFILES,
        CREATE_FUSION_PROFILE_CANDIDATES,
        SEED_PROFILE_MIDDLE_CANDIDATES,
        SEED_PROFILE_WORKER_CANDIDATES,
        DROP_OLD_FUSION_PROFILES,
    ],
};
