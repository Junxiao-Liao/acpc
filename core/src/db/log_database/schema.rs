use crate::db::{MigrationPlan, MigrationStep};

const CREATE_PROGRAM_RUNS: &str = "CREATE TABLE program_runs (
    id TEXT PRIMARY KEY NOT NULL,
    program TEXT NOT NULL,
    version TEXT NOT NULL,
    platform TEXT NOT NULL,
    process_id INTEGER NOT NULL,
    started_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    dropped_records INTEGER NOT NULL DEFAULT 0
)";

const CREATE_ERRORS: &str = "CREATE TABLE errors (
    id INTEGER PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    component TEXT NOT NULL,
    event TEXT NOT NULL,
    message TEXT NOT NULL,
    session_id TEXT,
    details TEXT,
    first_at_ms INTEGER NOT NULL,
    last_at_ms INTEGER NOT NULL,
    times INTEGER NOT NULL,
    FOREIGN KEY (run_id) REFERENCES program_runs (id) ON DELETE CASCADE
)";

const CREATE_ERRORS_SAME_INDEX: &str =
    "CREATE INDEX errors_same_idx ON errors (run_id, component, event, message)";

const CREATE_ERRORS_TIME_INDEX: &str = "CREATE INDEX errors_time_idx ON errors (last_at_ms)";

const CREATE_HOURLY_TIMINGS: &str = "CREATE TABLE hourly_timings (
    run_id TEXT NOT NULL,
    hour_start_ms INTEGER NOT NULL,
    operation TEXT NOT NULL,
    times INTEGER NOT NULL,
    failures INTEGER NOT NULL,
    total_us INTEGER NOT NULL,
    longest_us INTEGER NOT NULL,
    PRIMARY KEY (run_id, hour_start_ms, operation),
    FOREIGN KEY (run_id) REFERENCES program_runs (id) ON DELETE CASCADE
) WITHOUT ROWID";

const CREATE_HOURLY_TIMINGS_TIME_INDEX: &str =
    "CREATE INDEX hourly_timings_time_idx ON hourly_timings (hour_start_ms)";

const CREATE_SLOW_OPERATIONS: &str = "CREATE TABLE slow_operations (
    id INTEGER PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    subject TEXT,
    session_id TEXT,
    started_at_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    FOREIGN KEY (run_id) REFERENCES program_runs (id) ON DELETE CASCADE
)";

const CREATE_SLOW_OPERATIONS_RUN_INDEX: &str =
    "CREATE INDEX slow_operations_run_idx ON slow_operations (run_id)";

const CREATE_SLOW_OPERATIONS_TIME_INDEX: &str =
    "CREATE INDEX slow_operations_time_idx ON slow_operations (started_at_ms)";

const CREATE_CPU_PROFILES: &str = "CREATE TABLE cpu_profiles (
    id INTEGER PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    started_at_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    samples_per_second INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    stacks TEXT NOT NULL,
    FOREIGN KEY (run_id) REFERENCES program_runs (id) ON DELETE CASCADE
)";

const CREATE_CPU_PROFILES_RUN_INDEX: &str =
    "CREATE INDEX cpu_profiles_run_idx ON cpu_profiles (run_id)";

pub(super) const MIGRATION_PLAN: MigrationPlan = MigrationPlan {
    version: 1,
    label: "log",
    steps: &[MigrationStep {
        from_version: 0,
        ddl: &[
            CREATE_PROGRAM_RUNS,
            CREATE_ERRORS,
            CREATE_ERRORS_SAME_INDEX,
            CREATE_ERRORS_TIME_INDEX,
            CREATE_HOURLY_TIMINGS,
            CREATE_HOURLY_TIMINGS_TIME_INDEX,
            CREATE_SLOW_OPERATIONS,
            CREATE_SLOW_OPERATIONS_RUN_INDEX,
            CREATE_SLOW_OPERATIONS_TIME_INDEX,
            CREATE_CPU_PROFILES,
            CREATE_CPU_PROFILES_RUN_INDEX,
        ],
        legacy_columns: &[],
        backfills: &[],
    }],
};
