use super::support::*;

const LEGACY_SESSION: &str = "00000000-0000-4000-8000-000000000001";

async fn insert_retention_session(
    data_dir: &Path,
    session_id: &str,
    created_at_ms: i64,
) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    connection
        .execute(
            "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?1, ?2, ?3)",
            vec![
                rusqlite::types::Value::Text(session_id.to_owned()),
                rusqlite::types::Value::Text("/tmp/retention-gc".into()),
                rusqlite::types::Value::Integer(created_at_ms),
            ],
        )
        .await?;
    connection
        .execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?1, 1, 'session_created', '{\"kind\":\"session_created\"}')",
            vec![rusqlite::types::Value::Text(session_id.to_owned())],
        )
        .await?;
    Ok(())
}

async fn session_count(data_dir: &Path, session_id: &str) -> anyhow::Result<i64> {
    db::scalar_count(
        data_dir,
        &format!("SELECT COUNT(*) FROM sessions WHERE logical_session_id = '{session_id}'"),
    )
    .await
}

async fn insert_retention_batch(data_dir: &Path, rows: &[(String, i64)]) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    let sessions = rows
        .iter()
        .map(|(id, created)| format!("('{id}', '/tmp/retention-gc', {created})"))
        .collect::<Vec<_>>()
        .join(", ");
    let events = rows
        .iter()
        .map(|(id, _)| {
            format!("('{id}', 1, 'session_created', '{{\"kind\":\"session_created\"}}')")
        })
        .collect::<Vec<_>>()
        .join(", ");
    connection
        .execute_batch(&format!(
            "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES {sessions};
             INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES {events};"
        ))
        .await?;
    Ok(())
}

async fn total_sessions(data_dir: &Path) -> anyhow::Result<i64> {
    db::scalar_count(data_dir, "SELECT COUNT(*) FROM sessions").await
}

async fn wait_total_sessions(data_dir: &Path, expected: i64) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        let count = total_sessions(data_dir).await?;
        if count == expected {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!("retention GC left {count} sessions instead of {expected}");
        }
        sleep(Duration::from_millis(50)).await;
    }
}

fn lock_lease_file(world: &AcpcWorld, session_id: &str) -> anyhow::Result<std::fs::File> {
    let directory = world.data_dir.join("session-leases");
    std::fs::create_dir_all(&directory)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    acpc_core::db::restrict_file_mode(&mut options);
    let file = options.open(directory.join(session_id))?;
    file.try_lock()
        .expect("retention lease fixture should lock cleanly");
    Ok(file)
}

async fn wait_for_retention_prune(data_dir: &Path, session_id: &str) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        let count = session_count(data_dir, session_id).await?;
        if count == 0 {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!("expired session {session_id} was not pruned by retention GC");
        }
        sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn retention_gc_prunes_expired_inactive_sessions_without_touching_recent_or_locked_rows()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    db::seed_legacy_v0(&world.data_dir).await?;
    let now = now_ms()?;
    let recent = Uuid::new_v4().to_string();
    let active = Uuid::new_v4().to_string();
    insert_retention_session(&world.data_dir, &recent, now).await?;
    insert_retention_session(&world.data_dir, &active, now).await?;
    limits(&world, &["--max-age-days", "90"]).await;
    let active_lock = lock_lease_file(&world, &active)?;
    let active_lease_path = world.data_dir.join("session-leases").join(&active);

    let (mut host, _client, _) = launch_host(&world, true).await?;
    wait_for_retention_prune(&world.data_dir, LEGACY_SESSION).await?;
    assert_eq!(
        session_count(&world.data_dir, &recent).await?,
        1,
        "retention GC pruned a recent inactive session"
    );
    assert_eq!(
        session_count(&world.data_dir, &active).await?,
        1,
        "retention GC pruned a session whose lease is actively locked"
    );
    assert!(
        active_lease_path.exists(),
        "retention GC removed an actively locked lease file"
    );

    host.close_stdin();
    let stopped = host.wait_exit(15).await?;
    assert!(
        stopped.success(),
        "host did not shut down cleanly after retention GC: {}",
        stopped.stderr
    );
    drop(active_lock);
    Ok(())
}

#[tokio::test]
async fn retention_gc_enforces_session_count_cap_by_pruning_oldest_inactive_rows()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    db::seed_legacy_v0(&world.data_dir).await?;
    let base = now_ms()? - 3_600_000;
    let rows = (0..210)
        .map(|index| (Uuid::new_v4().to_string(), base + index))
        .collect::<Vec<_>>();
    insert_retention_batch(&world.data_dir, &rows).await?;
    limits(&world, &["--max-sessions", "200"]).await;

    let (mut host, _client, _) = launch_host(&world, true).await?;
    wait_total_sessions(&world.data_dir, 200).await?;
    for (id, _) in &rows[..10] {
        assert_eq!(
            session_count(&world.data_dir, id).await?,
            0,
            "retention count cap kept oldest inactive session {id}"
        );
    }
    assert_eq!(
        session_count(&world.data_dir, &rows[209].0).await?,
        1,
        "retention count cap pruned the newest inactive session"
    );
    assert_eq!(
        session_count(&world.data_dir, LEGACY_SESSION).await?,
        0,
        "retention count cap run kept the expired legacy session"
    );

    host.close_stdin();
    let stopped = host.wait_exit(15).await?;
    assert!(
        stopped.success(),
        "host did not shut down cleanly after retention count GC: {}",
        stopped.stderr
    );
    Ok(())
}

const PADDED_SESSION_BYTES: usize = 256 * 1024;

async fn insert_padded_sessions(data_dir: &Path, rows: &[(String, i64)]) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    let padding = "x".repeat(PADDED_SESSION_BYTES);
    for (id, created) in rows {
        connection
            .execute(
                "INSERT INTO sessions (logical_session_id, cwd, created_at_ms, last_activity_ms) VALUES (?1, '/tmp/retention-gc', ?2, ?2)",
                vec![
                    rusqlite::types::Value::Text(id.clone()),
                    rusqlite::types::Value::Integer(*created),
                ],
            )
            .await?;
        connection
            .execute(
                "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?1, 1, 'session_created', ?2)",
                vec![
                    rusqlite::types::Value::Text(id.clone()),
                    rusqlite::types::Value::Text(
                        json!({"kind": "session_created", "padding": padding}).to_string(),
                    ),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn used_bytes(data_dir: &Path) -> anyhow::Result<i64> {
    let pages = db::scalar_count(data_dir, "PRAGMA page_count").await?;
    let free_pages = db::scalar_count(data_dir, "PRAGMA freelist_count").await?;
    let page_size = db::scalar_count(data_dir, "PRAGMA page_size").await?;
    Ok((pages - free_pages) * page_size)
}

async fn allow_next_retention_run(data_dir: &Path, max_db_bytes: i64) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    connection
        .execute(
            "UPDATE local_settings SET storage_max_db_bytes = ?1, storage_last_gc_ms = 0 WHERE id = 1",
            vec![rusqlite::types::Value::Integer(max_db_bytes)],
        )
        .await?;
    Ok(())
}

async fn run_retention_through_host(world: &AcpcWorld) -> anyhow::Result<()> {
    let (mut host, _client, _) = launch_host(world, true).await?;
    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    while db::scalar_count(
        &world.data_dir,
        "SELECT storage_last_gc_ms FROM local_settings WHERE id = 1",
    )
    .await?
        == 0
    {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "retention GC never started"
        );
        sleep(Duration::from_millis(50)).await;
    }
    sleep(Duration::from_secs(2)).await;
    host.close_stdin();
    let stopped = host.wait_exit(15).await?;
    assert!(
        stopped.success(),
        "host did not shut down cleanly after the size cap GC: {}",
        stopped.stderr
    );
    Ok(())
}

#[tokio::test]
async fn retention_gc_size_cap_prunes_only_the_excess_and_stops_once_under_the_cap()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("retention-size", &simple_scenario("unused"));
    let base = now_ms()? - 3_600_000;
    let rows = (0..12)
        .map(|index| (Uuid::new_v4().to_string(), base + index))
        .collect::<Vec<_>>();
    insert_padded_sessions(&world.data_dir, &rows).await?;
    let padded = i64::try_from(PADDED_SESSION_BYTES)?;
    let cap = used_bytes(&world.data_dir).await? - 2 * padded - padded / 2;
    allow_next_retention_run(&world.data_dir, cap).await?;

    run_retention_through_host(&world).await?;
    let kept = total_sessions(&world.data_dir).await?;
    assert_eq!(kept, 9, "the size cap did not remove exactly the excess");
    for (id, _) in &rows[..3] {
        assert_eq!(
            session_count(&world.data_dir, id).await?,
            0,
            "the size cap kept oldest session {id}"
        );
    }
    let used = used_bytes(&world.data_dir).await?;
    assert!(
        used <= cap,
        "the size cap left {used} bytes in use for a cap of {cap}"
    );

    allow_next_retention_run(&world.data_dir, cap).await?;
    run_retention_through_host(&world).await?;
    assert_eq!(
        total_sessions(&world.data_dir).await?,
        kept,
        "a second run deleted more history although the database was under its cap"
    );
    Ok(())
}

async fn age_every_session(data_dir: &Path) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    connection
        .execute(
            "UPDATE sessions SET created_at_ms = 1000, last_activity_ms = 1000",
            (),
        )
        .await?;
    Ok(())
}

#[tokio::test]
async fn retention_gc_keeps_an_old_session_that_was_used_recently() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = simple_scenario("answer");
    scenario.repeat_last_prompt = true;
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    world.seed_fake_harness("retention-use", &scenario);
    let unused = world.prompt("retention-use", "first").await;
    let used = world.prompt("retention-use", "second").await;
    let unused = unused.session_id().expect("unused session ID");
    let used = used.session_id().expect("used session ID");
    age_every_session(&world.data_dir).await?;
    limits(&world, &["--max-age-days", "90"]).await;
    let resumed = world
        .run(&["--resume", &used, "--prompt", "again"], 15)
        .await;
    assert!(resumed.success(), "resume failed: {resumed:?}");
    allow_next_retention_run(&world.data_dir, 0).await?;
    run_retention_through_host(&world).await?;
    assert_eq!(
        session_count(&world.data_dir, &unused).await?,
        0,
        "retention kept a session that was not used for years"
    );
    assert_eq!(
        session_count(&world.data_dir, &used).await?,
        1,
        "retention deleted a session that was used moments ago"
    );
    Ok(())
}
