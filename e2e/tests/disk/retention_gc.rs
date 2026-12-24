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
                turso::Value::Text(session_id.to_owned()),
                turso::Value::Text("/tmp/retention-gc".into()),
                turso::Value::Integer(created_at_ms),
            ],
        )
        .await?;
    connection
        .execute(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?1, 1, 'session_created', '{\"kind\":\"session_created\"}')",
            vec![turso::Value::Text(session_id.to_owned())],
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

async fn insert_retention_batch(
    data_dir: &Path,
    rows: &[(String, i64)],
) -> anyhow::Result<()> {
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
async fn retention_gc_prunes_expired_inactive_sessions_without_touching_recent_or_locked_rows() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    db::seed_legacy_v0(&world.data_dir).await?;
    let now = now_ms()?;
    let recent = Uuid::new_v4().to_string();
    let active = Uuid::new_v4().to_string();
    insert_retention_session(&world.data_dir, &recent, now).await?;
    insert_retention_session(&world.data_dir, &active, now).await?;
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
async fn retention_gc_enforces_session_count_cap_by_pruning_oldest_inactive_rows() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    db::seed_legacy_v0(&world.data_dir).await?;
    let base = now_ms()? - 3_600_000;
    let rows = (0..210)
        .map(|index| (Uuid::new_v4().to_string(), base + index))
        .collect::<Vec<_>>();
    insert_retention_batch(&world.data_dir, &rows).await?;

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
