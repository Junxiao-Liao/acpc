use acpc_core::db::{LegacyColumn, MigrationPlan, MigrationStep};

pub(crate) const SCHEMA_VERSION: i64 = 6;

const CREATE_CHAT_PROJECTS: &str = "CREATE TABLE IF NOT EXISTS chat_projects (
    owner TEXT NOT NULL,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    instructions TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, id)
)";

const CREATE_CHATS: &str = "CREATE TABLE IF NOT EXISTS chats (
    owner TEXT NOT NULL,
    id TEXT NOT NULL,
    project_id TEXT,
    title TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id)
)";

const CREATE_CHAT_PROJECTS_INDEX: &str = "CREATE INDEX IF NOT EXISTS chat_projects_owner_created
ON chat_projects (owner, created_at_ms DESC, id DESC)";

const CREATE_CHATS_INDEX: &str = "CREATE INDEX IF NOT EXISTS chats_owner_created
ON chats (owner, created_at_ms DESC, id DESC)";

const CREATE_CHAT_EVENTS: &str = "CREATE TABLE IF NOT EXISTS chat_events (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    payload TEXT NOT NULL,
    PRIMARY KEY (owner, chat_id, seq),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id)
)";

const CREATE_PROJECT_DEFAULTS: &str = "CREATE TABLE IF NOT EXISTS project_defaults (
    owner TEXT NOT NULL,
    project_id TEXT NOT NULL,
    default_harness TEXT,
    default_model TEXT,
    PRIMARY KEY (owner, project_id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id) ON DELETE CASCADE
)";

const CREATE_PROJECT_FILES: &str = "CREATE TABLE IF NOT EXISTS project_files (
    owner TEXT NOT NULL,
    project_id TEXT NOT NULL,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, project_id, id),
    FOREIGN KEY (owner, project_id) REFERENCES chat_projects (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS chat_settings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    active_harness TEXT NOT NULL,
    active_model TEXT,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_PROJECT_FILES_INDEX: &str = "CREATE INDEX IF NOT EXISTS project_files_owner_project
ON project_files (owner, project_id, created_at_ms DESC, id DESC)";

const CREATE_CHAT_TURN_INDEX: &str = "CREATE TABLE IF NOT EXISTS chat_turn_index (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    start_seq INTEGER NOT NULL,
    end_seq INTEGER NOT NULL,
    answer_seq INTEGER NOT NULL,
    harness TEXT,
    model TEXT,
    native_session_id TEXT,
    index_version INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id, turn_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_TURN_INDEX_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS chat_turn_index_owner_chat_end
ON chat_turn_index (owner, chat_id, end_seq DESC)";

const CREATE_CHAT_TURN_INDEX_STATE: &str = "CREATE TABLE IF NOT EXISTS chat_turn_index_state (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    head INTEGER NOT NULL,
    index_hash TEXT NOT NULL,
    index_version INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_TURN_BINDINGS: &str = "CREATE TABLE IF NOT EXISTS chat_turn_bindings (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    PRIMARY KEY (owner, chat_id, seq),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_CONTEXT_SUMMARIES: &str = "CREATE TABLE IF NOT EXISTS chat_context_summaries (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    covered_seq INTEGER NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    revision_hash TEXT NOT NULL,
    content_revision_hash TEXT NOT NULL,
    budget_profile_hash TEXT NOT NULL,
    budget_context_tokens INTEGER NOT NULL,
    budget_reserve_tokens INTEGER NOT NULL,
    summary_version INTEGER NOT NULL,
    summary TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_PROMPT_ATTEMPTS: &str = "CREATE TABLE IF NOT EXISTS chat_prompt_attempts (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    status TEXT NOT NULL,
    turn_id TEXT,
    text TEXT,
    head INTEGER,
    error TEXT,
    research TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (owner, chat_id, request_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_CHAT_CREATION_REQUESTS: &str = "CREATE TABLE IF NOT EXISTS chat_creation_requests (
    owner TEXT NOT NULL,
    request_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    PRIMARY KEY(owner, request_id),
    FOREIGN KEY(owner, chat_id) REFERENCES chats(owner, id)
)";

const CREATE_CHAT_CONTROL_PREFERENCES: &str =
    "CREATE TABLE IF NOT EXISTS chat_control_preferences (
    owner TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    effort TEXT,
    PRIMARY KEY (owner, chat_id),
    FOREIGN KEY (owner, chat_id) REFERENCES chats (owner, id) ON DELETE CASCADE
)";

const CREATE_HOSTED_EFFORT_OPTIONS: &str = "CREATE TABLE IF NOT EXISTS hosted_effort_options (
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    options TEXT NOT NULL,
    current_value TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness, model)
)";

const CREATE_ENDED_SIGN_INS: &str = "CREATE TABLE IF NOT EXISTS ended_sign_ins (
    id TEXT NOT NULL PRIMARY KEY,
    expires_at INTEGER NOT NULL
)";

const CREATE_ACCOUNTS: &str = "CREATE TABLE IF NOT EXISTS accounts (
    name TEXT NOT NULL PRIMARY KEY,
    password_hash TEXT NOT NULL,
    added_at INTEGER NOT NULL
)";

const CREATE_SERVER_LOG: &str = "CREATE TABLE IF NOT EXISTS server_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at_ms INTEGER NOT NULL,
    level TEXT NOT NULL,
    text TEXT NOT NULL,
    details TEXT NOT NULL
)";

const DROP_PEOPLE: &str = "DROP TABLE IF EXISTS people";

const CREATE_SERVER_SETTINGS: &str = "CREATE TABLE IF NOT EXISTS server_settings (
    name TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL
)";

const CREATE_PROVIDER_KEYS: &str = "CREATE TABLE IF NOT EXISTS provider_keys (
    owner TEXT NOT NULL,
    provider TEXT NOT NULL,
    sealed TEXT NOT NULL,
    PRIMARY KEY (owner, provider)
)";

const CREATE_HARNESS_MODEL_RULES: &str = "CREATE TABLE IF NOT EXISTS harness_model_rules (
    owner TEXT NOT NULL,
    harness TEXT NOT NULL,
    place INTEGER NOT NULL,
    rule TEXT NOT NULL,
    PRIMARY KEY (owner, harness, place)
)";

const CREATE_HARNESS_MODELS: &str = "CREATE TABLE IF NOT EXISTS harness_models (
    owner TEXT NOT NULL,
    harness TEXT NOT NULL,
    place INTEGER NOT NULL,
    model TEXT NOT NULL,
    PRIMARY KEY (owner, harness, place)
)";

const CREATE_HARNESS_SWITCHES: &str = "CREATE TABLE IF NOT EXISTS harness_switches (
    harness TEXT NOT NULL PRIMARY KEY,
    is_on INTEGER NOT NULL
)";

const CREATE_HARNESS_SIGN_INS: &str = "CREATE TABLE IF NOT EXISTS harness_sign_ins (
    owner TEXT NOT NULL,
    harness TEXT NOT NULL,
    sign_in TEXT NOT NULL,
    sealed TEXT NOT NULL,
    PRIMARY KEY (owner, harness, sign_in)
)";

const CREATE_OWN_PROVIDERS: &str = "CREATE TABLE IF NOT EXISTS own_providers (
    owner TEXT NOT NULL,
    provider TEXT NOT NULL,
    name TEXT NOT NULL,
    address TEXT NOT NULL,
    format TEXT NOT NULL,
    PRIMARY KEY (owner, provider)
)";

const CREATE_WEB_SERVICES: &str = "CREATE TABLE IF NOT EXISTS web_services (
    service TEXT NOT NULL PRIMARY KEY,
    address TEXT
)";

const FRESH_DDL: &[&str] = &[
    CREATE_CHAT_PROJECTS,
    CREATE_CHATS,
    CREATE_CHAT_PROJECTS_INDEX,
    CREATE_CHATS_INDEX,
    CREATE_CHAT_EVENTS,
    CREATE_PROJECT_DEFAULTS,
    CREATE_PROJECT_FILES,
    CREATE_CHAT_SETTINGS,
    CREATE_PROJECT_FILES_INDEX,
    CREATE_CHAT_TURN_INDEX,
    CREATE_CHAT_TURN_INDEX_INDEX,
    CREATE_CHAT_TURN_INDEX_STATE,
    CREATE_CHAT_TURN_BINDINGS,
    CREATE_CHAT_CONTEXT_SUMMARIES,
    CREATE_CHAT_PROMPT_ATTEMPTS,
    CREATE_CHAT_CREATION_REQUESTS,
    CREATE_CHAT_CONTROL_PREFERENCES,
    CREATE_HOSTED_EFFORT_OPTIONS,
];

const LEGACY_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "chat_context_summaries",
        column: "summary_version",
        alteration: "ALTER TABLE chat_context_summaries ADD COLUMN summary_version INTEGER NOT NULL DEFAULT 2",
    },
    LegacyColumn {
        table: "chat_turn_index",
        column: "index_version",
        alteration: "ALTER TABLE chat_turn_index ADD COLUMN index_version INTEGER NOT NULL DEFAULT 0",
    },
];

const MIGRATE_V0_TO_V1: MigrationStep = MigrationStep {
    from_version: 0,
    ddl: FRESH_DDL,
    legacy_columns: LEGACY_COLUMNS,
    backfills: &[],
};

const V2_LEGACY_COLUMNS: &[LegacyColumn] = &[
    LegacyColumn {
        table: "chat_context_summaries",
        column: "content_revision_hash",
        alteration: "ALTER TABLE chat_context_summaries ADD COLUMN content_revision_hash TEXT NOT NULL DEFAULT ''",
    },
    LegacyColumn {
        table: "chat_context_summaries",
        column: "budget_profile_hash",
        alteration: "ALTER TABLE chat_context_summaries ADD COLUMN budget_profile_hash TEXT NOT NULL DEFAULT ''",
    },
    LegacyColumn {
        table: "chat_context_summaries",
        column: "budget_context_tokens",
        alteration: "ALTER TABLE chat_context_summaries ADD COLUMN budget_context_tokens INTEGER NOT NULL DEFAULT 0",
    },
    LegacyColumn {
        table: "chat_context_summaries",
        column: "budget_reserve_tokens",
        alteration: "ALTER TABLE chat_context_summaries ADD COLUMN budget_reserve_tokens INTEGER NOT NULL DEFAULT 0",
    },
];

const MIGRATE_V1_TO_V2: MigrationStep = MigrationStep {
    from_version: 1,
    ddl: &[],
    legacy_columns: V2_LEGACY_COLUMNS,
    backfills: &[],
};

const DROP_CHAT_SWITCH_BINDINGS: &str = "DROP TABLE IF EXISTS chat_switch_bindings";

const MIGRATE_V2_TO_V3: MigrationStep = MigrationStep {
    from_version: 2,
    ddl: &[CREATE_ENDED_SIGN_INS, DROP_CHAT_SWITCH_BINDINGS],
    legacy_columns: &[],
    backfills: &[],
};

const MIGRATE_V3_TO_V4: MigrationStep = MigrationStep {
    from_version: 3,
    ddl: &[
        CREATE_SERVER_SETTINGS,
        CREATE_PROVIDER_KEYS,
        CREATE_HARNESS_MODEL_RULES,
        CREATE_HARNESS_MODELS,
        CREATE_HARNESS_SWITCHES,
        CREATE_HARNESS_SIGN_INS,
    ],
    legacy_columns: &[LegacyColumn {
        table: "chat_prompt_attempts",
        column: "research",
        alteration: "ALTER TABLE chat_prompt_attempts ADD COLUMN research TEXT",
    }],
    backfills: &[],
};

const MIGRATE_V4_TO_V5: MigrationStep = MigrationStep {
    from_version: 4,
    ddl: &[CREATE_ACCOUNTS, CREATE_SERVER_LOG, DROP_PEOPLE],
    legacy_columns: &[],
    backfills: &[],
};

const MIGRATE_V5_TO_V6: MigrationStep = MigrationStep {
    from_version: 5,
    ddl: &[CREATE_OWN_PROVIDERS, CREATE_WEB_SERVICES],
    legacy_columns: &[],
    backfills: &[],
};

pub(crate) const MIGRATION_PLAN: MigrationPlan = MigrationPlan {
    version: SCHEMA_VERSION,
    label: "cloud.sqlite3",
    steps: &[
        MIGRATE_V0_TO_V1,
        MIGRATE_V1_TO_V2,
        MIGRATE_V2_TO_V3,
        MIGRATE_V3_TO_V4,
        MIGRATE_V4_TO_V5,
        MIGRATE_V5_TO_V6,
    ],
};
