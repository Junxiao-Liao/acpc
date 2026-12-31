use acpc_e2e::{acpc_world::AcpcWorld, db_fixtures as db};
use acpc_protocol::events::Event;
use uuid::Uuid;

const LEGACY_SESSION: &str = "00000000-0000-4000-8000-000000000001";
const SCHEMA_VERSION: i64 = 15;

#[tokio::test]
async fn fresh_local_database_uses_current_schema_and_reopens() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let id = Uuid::new_v4();
    let store = db::open_store(&world.data_dir).await?;
    store
        .create(id, world.workspace.to_str().expect("UTF-8 workspace"))
        .await?;
    drop(store);
    assert_eq!(db::user_version(&world.data_dir).await?, SCHEMA_VERSION);
    let store = db::open_store(&world.data_dir).await?;
    assert_eq!(store.head(id).await?, 1);
    let settings = store.load_settings().await?;
    assert_eq!(settings.approval_mode, "manual");
    assert!(settings.delegation_include_session_brief);
    assert_eq!(stored_limits(&world).await?, [0, 0, 0, 0]);
    assert_assignment_schema(&world).await?;
    assert_events_are_found_by_index(&world).await?;
    Ok(())
}

async fn assert_assignment_schema(world: &AcpcWorld) -> anyhow::Result<()> {
    let columns = db::table_columns(&world.data_dir, "subagent_assignments").await?;
    for column in [
        "handle",
        "session_id",
        "parent_scope",
        "tier",
        "worker_name",
        "spawn_seq",
        "harness_id",
        "model_id",
        "effort",
        "native_session_id",
        "task_text",
        "attempt",
        "status",
        "failure_kind",
        "last_summary",
        "outcome_consumed",
        "created_at_ms",
        "updated_at_ms",
        "ended_at_ms",
        "candidate",
        "elapsed_ms",
    ] {
        assert!(
            columns.iter().any(|candidate| candidate == column),
            "missing subagent_assignments.{column}: {columns:?}"
        );
    }
    Ok(())
}

async fn assert_events_are_found_by_index(world: &AcpcWorld) -> anyhow::Result<()> {
    let events = "FROM session_events WHERE logical_session_id = 'a'";
    for (query, search) in [
        (
            format!("SELECT payload {events} AND seq > 9 ORDER BY seq LIMIT 256"),
            "(logical_session_id=? AND seq>?)",
        ),
        (
            format!("SELECT payload {events} AND kind = 'b' ORDER BY seq DESC LIMIT 1"),
            "(logical_session_id=? AND kind=?)",
        ),
    ] {
        let plan = db::query_plan(&world.data_dir, &query).await?;
        assert!(plan.ends_with(search), "{query}: {plan}");
    }
    Ok(())
}

async fn assert_legacy_settings(
    world: &AcpcWorld,
    store: &acpc_core::LocalEventStore,
) -> anyhow::Result<()> {
    let settings = store.load_settings().await?;
    assert_eq!(settings.lead_harness.as_deref(), Some("legacy-harness"));
    assert_eq!(settings.approval_mode, "manual");
    assert!(!settings.bridge_enabled);
    assert!(settings.delegation_include_session_brief);
    assert_eq!(stored_limits(world).await?, [0, 0, 0, 0]);
    let columns = db::table_columns(&world.data_dir, "local_settings").await?;
    for column in [
        "delegation_timeout_secs",
        "delegation_include_session_brief",
        "storage_max_sessions",
        "storage_max_session_age_days",
        "storage_max_db_bytes",
        "storage_last_gc_ms",
    ] {
        assert!(columns.iter().any(|existing| existing == column));
    }
    Ok(())
}

async fn assert_legacy_preserved(world: &AcpcWorld) -> anyhow::Result<()> {
    assert_eq!(db::user_version(&world.data_dir).await?, SCHEMA_VERSION);
    let store = db::open_store(&world.data_dir).await?;
    let rows = store.replay(LEGACY_SESSION.parse()?, 0).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].seq, 1);
    assert!(matches!(rows[0].event, Event::SessionCreated));
    let harnesses = store.list_harnesses().await?;
    let harness = &harnesses["legacy-harness"];
    assert_eq!(harness.command, "/bin/legacy");
    assert_eq!(
        harness.env.get("LEGACY_FLAG").map(String::as_str),
        Some("keep-me")
    );
    assert_legacy_settings(world, &store).await?;
    assert_assignment_schema(world).await?;
    assert_events_are_found_by_index(world).await?;
    assert_eq!(
        db::scalar_count(
            &world.data_dir,
            &format!(
                "SELECT last_activity_ms FROM sessions WHERE logical_session_id = '{LEGACY_SESSION}'"
            )
        )
        .await?,
        1000
    );
    Ok(())
}

#[tokio::test]
async fn legacy_database_backfills_columns_without_data_loss() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    db::seed_legacy_v0(&world.data_dir).await?;
    assert_eq!(db::user_version(&world.data_dir).await?, 0);
    let output = world.run(&["harness", "list"], 15).await;
    assert!(output.success(), "{}", output.stderr);
    assert_legacy_preserved(&world).await
}

#[tokio::test]
async fn version_6_assignments_are_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let session = Uuid::new_v4();
    let workspace = world.workspace.to_str().expect("UTF-8 workspace");
    db::open_store(&world.data_dir)
        .await?
        .create(session, workspace)
        .await?;
    db::connect(&world.data_dir)
        .await?
        .execute_batch(&format!(
            "ALTER TABLE subagent_assignments DROP COLUMN candidate;
             ALTER TABLE subagent_assignments DROP COLUMN elapsed_ms;
             INSERT INTO subagent_assignments (
                 handle, session_id, parent_scope, tier, worker_name, spawn_seq, harness_id,
                 model_id, task_text, attempt, status, created_at_ms, updated_at_ms, ended_at_ms
             ) VALUES (
                 'old-handle', '{session}', '{session}', 'worker', 'helper', 1, 'worker',
                 'large', 'hard work', 1, 'failed', 1000, 5000, 5000
             );
             PRAGMA user_version = 6;"
        ))
        .await?;
    let output = world.run(&["harness", "list"], 15).await;
    assert!(output.success(), "{}", output.stderr);
    assert_eq!(db::user_version(&world.data_dir).await?, SCHEMA_VERSION);
    assert_assignment_schema(&world).await?;
    assert_events_are_found_by_index(&world).await?;
    let kept = "SELECT COUNT(*) FROM subagent_assignments WHERE handle = 'old-handle' \
                AND model_id = 'large' AND status = 'failed' AND ended_at_ms = 5000 \
                AND candidate IS NULL AND elapsed_ms IS NULL";
    assert_eq!(db::scalar_count(&world.data_dir, kept).await?, 1);
    Ok(())
}

async fn stored_limits(world: &AcpcWorld) -> anyhow::Result<[u64; 4]> {
    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    Ok([
        settings.delegation_timeout_secs,
        settings.storage.max_sessions,
        settings.storage.max_session_age_days,
        settings.storage.max_db_bytes,
    ])
}

#[tokio::test]
async fn version_8_loses_only_the_limits_nobody_chose() -> anyhow::Result<()> {
    const OLD_SIZE: u64 = 512 * 1024 * 1024;
    for (old, kept) in [
        ([600, 200, 90, OLD_SIZE], [0, 0, 0, 0]),
        ([900, 200, 90, OLD_SIZE], [900, 0, 0, 0]),
        ([600, 200, 30, OLD_SIZE], [0, 200, 30, OLD_SIZE]),
        ([600, 0, 0, 0], [0, 0, 0, 0]),
    ] {
        let world = AcpcWorld::new();
        drop(db::open_store(&world.data_dir).await?);
        let [timeout, sessions, days, size] = old;
        db::connect(&world.data_dir)
            .await?
            .execute_batch(&format!(
                "UPDATE local_settings SET delegation_timeout_secs = {timeout},
                     storage_max_sessions = {sessions},
                     storage_max_session_age_days = {days},
                     storage_max_db_bytes = {size};
                 PRAGMA user_version = 8;"
            ))
            .await?;
        assert_eq!(stored_limits(&world).await?, kept, "from {old:?}");
        assert_eq!(db::user_version(&world.data_dir).await?, SCHEMA_VERSION);
    }
    Ok(())
}

#[tokio::test]
async fn version_8_saves_windows_folders_the_way_programs_understand_them() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = db::open_store(&world.data_dir).await?;
    for folder in [r"\\?\C:\work", r"\\?\UNC\server\share", "/work"] {
        store.create(uuid::Uuid::new_v4(), folder).await?;
        store.append_prompt_history(folder, "hello").await?;
    }
    drop(store);
    db::connect(&world.data_dir)
        .await?
        .execute_batch("PRAGMA user_version = 8;")
        .await?;
    drop(db::open_store(&world.data_dir).await?);
    for table in ["sessions", "prompt_history"] {
        let kept = format!(
            r"SELECT COUNT(DISTINCT cwd) FROM {table}
            WHERE cwd IN ('C:\work', '\\?\UNC\server\share', '/work')"
        );
        assert_eq!(
            db::scalar_count(&world.data_dir, &kept).await?,
            3,
            "{table}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn future_and_corrupt_databases_are_not_reinitialized() -> anyhow::Result<()> {
    let future = AcpcWorld::new();
    db::seed_future_version(&future.data_dir).await?;
    let output = future.run(&["harness", "list"], 15).await;
    assert!(!output.success());
    assert!(
        output.stderr.contains(&format!(
            "schema version 99 is newer than supported version {SCHEMA_VERSION}"
        )),
        "{}",
        output.stderr
    );
    assert_eq!(db::user_version(&future.data_dir).await?, 99);
    assert_eq!(db::table_names(&future.data_dir).await?, vec!["sessions"]);
    let corrupt = AcpcWorld::new();
    db::seed_corrupted(&corrupt.data_dir)?;
    let path = corrupt.data_dir.join("acpc.db");
    let original = std::fs::read(&path)?;
    let output = corrupt.run(&["harness", "list"], 15).await;
    assert!(!output.success());
    assert_eq!(std::fs::read(path)?, original);
    Ok(())
}

#[tokio::test]
async fn stress_eight_processes_migrate_fresh_and_legacy_databases() -> anyhow::Result<()> {
    for legacy in [false, true] {
        let world = AcpcWorld::new();
        if legacy {
            db::seed_legacy_v0(&world.data_dir).await?;
        }
        let outcomes =
            futures_util::future::join_all((0..8).map(|_| world.run(&["harness", "list"], 30)))
                .await;
        for output in outcomes {
            assert!(output.success(), "legacy={legacy}: {}", output.stderr);
        }
        for _ in 0..4 {
            let watching = db::user_version(&world.data_dir);
            let listing =
                futures_util::future::join_all((0..4).map(|_| world.run(&["harness", "list"], 30)));
            let (version, outcomes) = tokio::join!(watching, listing);
            assert_eq!(version?, SCHEMA_VERSION);
            for output in outcomes {
                assert!(output.success(), "legacy={legacy}: {}", output.stderr);
            }
        }
        if legacy {
            assert_legacy_preserved(&world).await?;
        }
        assert_eq!(
            db::scalar_count(
                &world.data_dir,
                "SELECT COUNT(*) FROM local_settings WHERE id = 1"
            )
            .await?,
            1
        );
    }
    Ok(())
}

#[tokio::test]
async fn version_13_names_why_each_worker_stopped() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let session = uuid::Uuid::new_v4();
    db::open_store(&world.data_dir)
        .await?
        .create(session, &world.workspace.display().to_string())
        .await?;
    let connection = db::connect(&world.data_dir).await?;
    connection
        .execute_batch(
            "ALTER TABLE subagent_assignments DROP COLUMN failure_kind;
             ALTER TABLE subagent_assignments ADD COLUMN failure_class TEXT CHECK (failure_class IN
                 ('transient_crash', 'oom', 'transport_eof', 'timeout', 'cancelled', 'fatal_error'));
             PRAGMA user_version = 13;",
        )
        .await?;
    let kinds = [
        ("failed", Some("transient_crash"), Some("failed")),
        ("failed", Some("fatal_error"), Some("failed")),
        ("failed", Some("oom"), Some("harness_lost")),
        ("failed", Some("transport_eof"), Some("harness_lost")),
        ("failed", Some("timeout"), Some("timed_out")),
        ("cancelled", Some("cancelled"), Some("cancelled")),
        ("orphaned", Some("transient_crash"), Some("harness_lost")),
        ("completed", None, None),
    ];
    let quoted =
        |text: Option<&str>| text.map_or_else(|| "NULL".to_owned(), |text| format!("'{text}'"));
    for (index, (status, class, _)) in kinds.iter().enumerate() {
        connection
            .execute_batch(&format!(
                "INSERT INTO subagent_assignments (handle, session_id, parent_scope, tier,
                     worker_name, spawn_seq, harness_id, task_text, attempt, status, failure_class,
                     created_at_ms, updated_at_ms)
                 VALUES ('worker-{index}', '{session}', '{session}', 'worker', 'helper', 1,
                     'worker', 'task', 1, '{status}', {}, 1, 1);",
                quoted(*class)
            ))
            .await?;
    }
    drop(connection);
    drop(db::open_store(&world.data_dir).await?);
    assert_eq!(db::user_version(&world.data_dir).await?, SCHEMA_VERSION);
    assert_assignment_schema(&world).await?;
    for (index, (_, class, kind)) in kinds.iter().enumerate() {
        let kept = format!(
            "SELECT COUNT(*) FROM subagent_assignments
             WHERE handle = 'worker-{index}' AND failure_kind IS {}",
            quoted(*kind)
        );
        assert_eq!(
            db::scalar_count(&world.data_dir, &kept).await?,
            1,
            "{class:?} becomes {kind:?}"
        );
    }
    Ok(())
}
