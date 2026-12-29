use crate::db::{LegacyColumn, MigrationPlan, MigrationStep};

mod candidate_notes;
mod event_statistics;
mod failure_kinds;
mod fork_session_ids;
mod no_default_limits;
mod subagent_tool_rights;
mod tier_candidates;
mod windows_folders;

use candidate_notes::MIGRATE_V11_TO_V12;
use event_statistics::MIGRATE_V7_TO_V8;
use failure_kinds::MIGRATE_V13_TO_V14;
use fork_session_ids::MIGRATE_V12_TO_V13;
use no_default_limits::MIGRATE_V8_TO_V9;
use subagent_tool_rights::MIGRATE_V9_TO_V10;
use tier_candidates::MIGRATE_V5_TO_V6;

pub(crate) const SCHEMA_VERSION: i64 = 14;

const CREATE_SESSIONS: &str = "CREATE TABLE IF NOT EXISTS sessions (
    logical_session_id TEXT PRIMARY KEY NOT NULL,
    cwd TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    parent_session_id TEXT,
    fork_seq INTEGER,
    title TEXT
)";

const CREATE_SESSION_EVENTS: &str = "CREATE TABLE IF NOT EXISTS session_events (
    logical_session_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    kind TEXT NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (logical_session_id, seq),
    FOREIGN KEY (logical_session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
)";

const CREATE_SESSION_EVENTS_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS session_events_session_kind_seq
ON session_events (logical_session_id, kind, seq DESC)";

const CREATE_SESSIONS_CREATED_INDEX: &str = "CREATE INDEX IF NOT EXISTS sessions_created_idx
ON sessions (created_at_ms DESC, logical_session_id DESC)";

const CREATE_SESSION_HISTORY_CHECKPOINTS: &str =
    "CREATE TABLE IF NOT EXISTS session_history_checkpoints (
    logical_session_id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL,
    floor INTEGER NOT NULL CHECK (floor > 0),
    head INTEGER NOT NULL CHECK (head >= 0),
    state_json TEXT NOT NULL,
    facts_json TEXT NOT NULL,
    checksum TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    FOREIGN KEY (logical_session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
)";

const CREATE_HARNESSES: &str = "CREATE TABLE IF NOT EXISTS harnesses (
    harness_id TEXT PRIMARY KEY NOT NULL,
    command TEXT NOT NULL,
    consumer_subscription INTEGER NOT NULL DEFAULT 0,
    login_command TEXT,
    default_model TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
)";

const CREATE_HARNESS_MODELS: &str = "CREATE TABLE IF NOT EXISTS harness_models (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    model_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_EFFORT_OPTIONS: &str = "CREATE TABLE IF NOT EXISTS harness_effort_options (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    option_value TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    option_group TEXT,
    PRIMARY KEY (harness_id, position),
    UNIQUE (harness_id, option_value),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_MODEL_EFFORT_OPTIONS: &str =
    "CREATE TABLE IF NOT EXISTS harness_model_effort_options (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    option_value TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    option_group TEXT,
    PRIMARY KEY (harness_id, model_id, position),
    UNIQUE (harness_id, model_id, option_value),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_MODEL_EFFORT_PROBES: &str =
    "CREATE TABLE IF NOT EXISTS harness_model_effort_probes (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    probed_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_MODEL_EFFORT: &str = "CREATE TABLE IF NOT EXISTS harness_model_effort (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    thought_level TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_TIER_MODEL_PREFERENCES: &str = "CREATE TABLE IF NOT EXISTS tier_model_preferences (
    tier TEXT NOT NULL CHECK (tier IN ('lead', 'middle', 'worker')),
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (tier, harness_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_TIER_MODEL_EFFORT: &str = "CREATE TABLE IF NOT EXISTS tier_model_effort (
    tier TEXT NOT NULL CHECK (tier IN ('lead', 'middle', 'worker')),
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    thought_level TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (tier, harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_ARGS: &str = "CREATE TABLE IF NOT EXISTS harness_args (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (harness_id, position),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_ENV: &str = "CREATE TABLE IF NOT EXISTS harness_env (
    harness_id TEXT NOT NULL,
    env_key TEXT NOT NULL,
    env_value TEXT NOT NULL,
    PRIMARY KEY (harness_id, env_key),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_HARNESS_LOGIN_ARGS: &str = "CREATE TABLE IF NOT EXISTS harness_login_args (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (harness_id, position),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
)";

const CREATE_LOCAL_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS local_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    tier_mode TEXT NOT NULL DEFAULT 'solo',
    lead_harness_id TEXT,
    lead_model_id TEXT,
    middle_harness_id TEXT,
    middle_model_id TEXT,
    worker_harness_id TEXT,
    worker_model_id TEXT,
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
    FOREIGN KEY (middle_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (worker_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (handoff_summarize_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL
)";

const CREATE_ADDITIONAL_DIRECTORIES: &str = "CREATE TABLE IF NOT EXISTS additional_directories (
    position INTEGER PRIMARY KEY NOT NULL,
    path TEXT NOT NULL UNIQUE
)";

const CREATE_FUSION_PROFILES: &str = "CREATE TABLE IF NOT EXISTS fusion_profiles (
    profile_name TEXT PRIMARY KEY NOT NULL,
    tier_mode TEXT NOT NULL,
    lead_harness_id TEXT NOT NULL,
    lead_model_id TEXT,
    middle_harness_id TEXT,
    middle_model_id TEXT,
    worker_harness_id TEXT,
    worker_model_id TEXT,
    layering_policy TEXT NOT NULL DEFAULT 'flexible',
    FOREIGN KEY (lead_harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE,
    FOREIGN KEY (middle_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (worker_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL
)";

const CREATE_ACP_REGISTRY_AGENTS: &str = "CREATE TABLE IF NOT EXISTS acp_registry_agents (
    agent_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    description TEXT NOT NULL,
    repository TEXT,
    website TEXT,
    binary_cmd TEXT,
    npx_package TEXT,
    uvx_package TEXT,
    synced_at_ms INTEGER NOT NULL
)";

const CREATE_ACP_REGISTRY_AGENT_ARGS: &str = "CREATE TABLE IF NOT EXISTS acp_registry_agent_args (
    agent_id TEXT NOT NULL,
    distribution_kind TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (agent_id, distribution_kind, position),
    FOREIGN KEY (agent_id) REFERENCES acp_registry_agents (agent_id) ON DELETE CASCADE
)";

const CREATE_PROMPT_HISTORY: &str = "CREATE TABLE IF NOT EXISTS prompt_history (
    cwd TEXT NOT NULL,
    prompt TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
)";

const CREATE_PROMPT_HISTORY_INDEX: &str = "CREATE INDEX IF NOT EXISTS prompt_history_cwd_idx
ON prompt_history (cwd, created_at_ms DESC)";

const CREATE_SUBAGENT_ASSIGNMENTS: &str = "CREATE TABLE IF NOT EXISTS subagent_assignments (
    handle TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    parent_scope TEXT NOT NULL,
    tier TEXT NOT NULL CHECK (tier IN ('middle', 'worker')),
    worker_name TEXT NOT NULL,
    spawn_seq INTEGER NOT NULL,
    harness_id TEXT NOT NULL,
    native_session_id TEXT,
    task_text TEXT NOT NULL,
    attempt INTEGER NOT NULL CHECK (attempt > 0),
    status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'cancelled', 'orphaned')),
    failure_class TEXT CHECK (failure_class IN ('transient_crash', 'oom', 'transport_eof', 'timeout', 'cancelled', 'fatal_error')),
    last_summary TEXT,
    outcome_consumed INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    FOREIGN KEY (session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
)";

const CREATE_SUBAGENT_ASSIGNMENTS_STATUS_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS subagent_assignments_session_status_idx
ON subagent_assignments (session_id, status)";

const CREATE_SUBAGENT_ASSIGNMENTS_SCOPE_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS subagent_assignments_scope_idx
ON subagent_assignments (session_id, parent_scope, outcome_consumed)";

const FRESH_DDL: &[&str] = &[
    CREATE_SESSIONS,
    CREATE_SESSION_EVENTS,
    CREATE_SESSION_EVENTS_INDEX,
    CREATE_SESSIONS_CREATED_INDEX,
    CREATE_SESSION_HISTORY_CHECKPOINTS,
    CREATE_HARNESSES,
    CREATE_HARNESS_MODELS,
    CREATE_HARNESS_EFFORT_OPTIONS,
    CREATE_HARNESS_MODEL_EFFORT_OPTIONS,
    CREATE_HARNESS_MODEL_EFFORT_PROBES,
    CREATE_HARNESS_MODEL_EFFORT,
    CREATE_TIER_MODEL_PREFERENCES,
    CREATE_TIER_MODEL_EFFORT,
    CREATE_HARNESS_ARGS,
    CREATE_HARNESS_ENV,
    CREATE_HARNESS_LOGIN_ARGS,
    CREATE_LOCAL_SETTINGS,
    CREATE_ADDITIONAL_DIRECTORIES,
    CREATE_FUSION_PROFILES,
    CREATE_ACP_REGISTRY_AGENTS,
    CREATE_ACP_REGISTRY_AGENT_ARGS,
    CREATE_PROMPT_HISTORY,
    CREATE_PROMPT_HISTORY_INDEX,
];

const LEGACY_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "harnesses",
        column: "default_model",
        alteration: "ALTER TABLE harnesses ADD COLUMN default_model TEXT",
    },
    LegacyColumn {
        table: "local_settings",
        column: "layering_policy",
        alteration: "ALTER TABLE local_settings ADD COLUMN layering_policy TEXT NOT NULL DEFAULT 'flexible'",
    },
    LegacyColumn {
        table: "fusion_profiles",
        column: "layering_policy",
        alteration: "ALTER TABLE fusion_profiles ADD COLUMN layering_policy TEXT NOT NULL DEFAULT 'flexible'",
    },
    LegacyColumn {
        table: "local_settings",
        column: "theme",
        alteration: "ALTER TABLE local_settings ADD COLUMN theme TEXT NOT NULL DEFAULT 'auto'",
    },
    LegacyColumn {
        table: "local_settings",
        column: "approval_mode",
        alteration: "ALTER TABLE local_settings ADD COLUMN approval_mode TEXT NOT NULL DEFAULT 'manual'",
    },
    LegacyColumn {
        table: "sessions",
        column: "parent_session_id",
        alteration: "ALTER TABLE sessions ADD COLUMN parent_session_id TEXT",
    },
    LegacyColumn {
        table: "sessions",
        column: "fork_seq",
        alteration: "ALTER TABLE sessions ADD COLUMN fork_seq INTEGER",
    },
    LegacyColumn {
        table: "sessions",
        column: "title",
        alteration: "ALTER TABLE sessions ADD COLUMN title TEXT",
    },
    LegacyColumn {
        table: "local_settings",
        column: "bridge_origin",
        alteration: "ALTER TABLE local_settings ADD COLUMN bridge_origin TEXT",
    },
    LegacyColumn {
        table: "local_settings",
        column: "bridge_enabled",
        alteration: "ALTER TABLE local_settings ADD COLUMN bridge_enabled INTEGER NOT NULL DEFAULT 0",
    },
];

const V2_DDL: &[&str] = &[
    CREATE_SUBAGENT_ASSIGNMENTS,
    CREATE_SUBAGENT_ASSIGNMENTS_STATUS_INDEX,
    CREATE_SUBAGENT_ASSIGNMENTS_SCOPE_INDEX,
];

const V2_LEGACY_COLUMNS: &[LegacyColumn] = &[LegacyColumn {
    table: "local_settings",
    column: "delegation_timeout_secs",
    alteration: "ALTER TABLE local_settings ADD COLUMN delegation_timeout_secs INTEGER NOT NULL DEFAULT 600",
}];

const MIGRATE_V0_TO_V1: MigrationStep = MigrationStep {
    from_version: 0,
    ddl: FRESH_DDL,
    legacy_columns: LEGACY_COLUMNS,
    backfills: &[],
};

const MIGRATE_V1_TO_V2: MigrationStep = MigrationStep {
    from_version: 1,
    ddl: V2_DDL,
    legacy_columns: V2_LEGACY_COLUMNS,
    backfills: &[],
};

const V3_LEGACY_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "local_settings",
        column: "storage_max_sessions",
        alteration: "ALTER TABLE local_settings ADD COLUMN storage_max_sessions INTEGER NOT NULL DEFAULT 200",
    },
    LegacyColumn {
        table: "local_settings",
        column: "storage_max_session_age_days",
        alteration: "ALTER TABLE local_settings ADD COLUMN storage_max_session_age_days INTEGER NOT NULL DEFAULT 90",
    },
    LegacyColumn {
        table: "local_settings",
        column: "storage_max_db_bytes",
        alteration: "ALTER TABLE local_settings ADD COLUMN storage_max_db_bytes INTEGER NOT NULL DEFAULT 536870912",
    },
    LegacyColumn {
        table: "local_settings",
        column: "storage_last_gc_ms",
        alteration: "ALTER TABLE local_settings ADD COLUMN storage_last_gc_ms INTEGER NOT NULL DEFAULT 0",
    },
];

const MIGRATE_V2_TO_V3: MigrationStep = MigrationStep {
    from_version: 2,
    ddl: &[],
    legacy_columns: V3_LEGACY_COLUMNS,
    backfills: &[],
};

const V4_LEGACY_COLUMNS: &[LegacyColumn] = &[LegacyColumn {
    table: "local_settings",
    column: "delegation_include_session_brief",
    alteration: "ALTER TABLE local_settings ADD COLUMN delegation_include_session_brief INTEGER NOT NULL DEFAULT 1",
}];

const MIGRATE_V3_TO_V4: MigrationStep = MigrationStep {
    from_version: 3,
    ddl: &[],
    legacy_columns: V4_LEGACY_COLUMNS,
    backfills: &[],
};

const V5_LEGACY_COLUMNS: &[LegacyColumn] = &[LegacyColumn {
    table: "sessions",
    column: "last_activity_ms",
    alteration: "ALTER TABLE sessions ADD COLUMN last_activity_ms INTEGER NOT NULL DEFAULT 0",
}];

const V5_BACKFILLS: &[&str] = &["UPDATE sessions SET last_activity_ms = COALESCE(
    (
        SELECT MAX(updated_at_ms) FROM session_history_checkpoints
        WHERE session_history_checkpoints.logical_session_id = sessions.logical_session_id
            AND updated_at_ms > sessions.created_at_ms
    ),
    created_at_ms
)"];

const MIGRATE_V4_TO_V5: MigrationStep = MigrationStep {
    from_version: 4,
    ddl: &[],
    legacy_columns: V5_LEGACY_COLUMNS,
    backfills: V5_BACKFILLS,
};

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

const MIGRATE_V6_TO_V7: MigrationStep = MigrationStep {
    from_version: 6,
    ddl: &[],
    legacy_columns: V7_LEGACY_COLUMNS,
    backfills: &[],
};

const V11_LEGACY_COLUMNS: &[LegacyColumn] = &[LegacyColumn {
    table: "local_settings",
    column: "bridge_account",
    alteration: "ALTER TABLE local_settings ADD COLUMN bridge_account TEXT",
}];

const MIGRATE_V10_TO_V11: MigrationStep = MigrationStep {
    from_version: 10,
    ddl: &[],
    legacy_columns: V11_LEGACY_COLUMNS,
    backfills: &[],
};

pub(crate) const MIGRATION_PLAN: MigrationPlan = MigrationPlan {
    version: SCHEMA_VERSION,
    label: "acpc.db",
    steps: &[
        MIGRATE_V0_TO_V1,
        MIGRATE_V1_TO_V2,
        MIGRATE_V2_TO_V3,
        MIGRATE_V3_TO_V4,
        MIGRATE_V4_TO_V5,
        MIGRATE_V5_TO_V6,
        MIGRATE_V6_TO_V7,
        MIGRATE_V7_TO_V8,
        MIGRATE_V8_TO_V9,
        MIGRATE_V9_TO_V10,
        MIGRATE_V10_TO_V11,
        MIGRATE_V11_TO_V12,
        MIGRATE_V12_TO_V13,
        MIGRATE_V13_TO_V14,
    ],
};
