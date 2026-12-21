CREATE TABLE IF NOT EXISTS sessions (
    logical_session_id TEXT PRIMARY KEY NOT NULL,
    cwd TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS session_events (
    logical_session_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    kind TEXT NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (logical_session_id, seq),
    FOREIGN KEY (logical_session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS session_events_session_kind_seq
ON session_events (logical_session_id, kind, seq DESC);

CREATE INDEX IF NOT EXISTS sessions_created_idx
ON sessions (created_at_ms DESC, logical_session_id DESC);

CREATE TABLE IF NOT EXISTS session_history_checkpoints (
    logical_session_id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL,
    floor INTEGER NOT NULL CHECK (floor > 0),
    head INTEGER NOT NULL CHECK (head >= 0),
    state_json TEXT NOT NULL,
    facts_json TEXT NOT NULL,
    checksum TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    FOREIGN KEY (logical_session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harnesses (
    harness_id TEXT PRIMARY KEY NOT NULL,
    command TEXT NOT NULL,
    consumer_subscription INTEGER NOT NULL DEFAULT 0,
    login_command TEXT,
    default_model TEXT,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS harness_models (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    model_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_effort_options (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    option_value TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    option_group TEXT,
    PRIMARY KEY (harness_id, position),
    UNIQUE (harness_id, option_value),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_model_effort_options (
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
);

CREATE TABLE IF NOT EXISTS harness_model_effort_probes (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    probed_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_model_effort (
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    thought_level TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS tier_model_preferences (
    tier TEXT NOT NULL CHECK (tier IN ('lead', 'middle', 'worker')),
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (tier, harness_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS tier_model_effort (
    tier TEXT NOT NULL CHECK (tier IN ('lead', 'middle', 'worker')),
    harness_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    thought_level TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (tier, harness_id, model_id),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_args (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (harness_id, position),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_env (
    harness_id TEXT NOT NULL,
    env_key TEXT NOT NULL,
    env_value TEXT NOT NULL,
    PRIMARY KEY (harness_id, env_key),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS harness_login_args (
    harness_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (harness_id, position),
    FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS local_settings (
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
    FOREIGN KEY (lead_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (middle_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (worker_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
    FOREIGN KEY (handoff_summarize_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS additional_directories (
    position INTEGER PRIMARY KEY NOT NULL,
    path TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS fusion_profiles (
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
);

CREATE TABLE IF NOT EXISTS acp_registry_agents (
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
);

CREATE TABLE IF NOT EXISTS acp_registry_agent_args (
    agent_id TEXT NOT NULL,
    distribution_kind TEXT NOT NULL,
    position INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (agent_id, distribution_kind, position),
    FOREIGN KEY (agent_id) REFERENCES acp_registry_agents (agent_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS prompt_history (
    cwd TEXT NOT NULL,
    prompt TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS prompt_history_cwd_idx
ON prompt_history (cwd, created_at_ms DESC);
