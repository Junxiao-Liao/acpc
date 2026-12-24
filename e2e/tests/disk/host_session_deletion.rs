use super::support::*;

async fn insert_deletion_probe_rows(data_dir: &Path, session_id: &str) -> anyhow::Result<()> {
    let connection = db::connect(data_dir).await?;
    connection
        .execute(
            "INSERT OR REPLACE INTO session_history_checkpoints (logical_session_id, version, floor, head, state_json, facts_json, checksum, updated_at_ms) VALUES (?1, 1, 1, 1, '{}', '{}', 'deletion-probe', 1)",
            [session_id.to_owned()],
        )
        .await?;
    connection
        .execute(
            "INSERT INTO subagent_assignments (handle, session_id, parent_scope, tier, worker_name, spawn_seq, harness_id, native_session_id, task_text, attempt, status, failure_class, last_summary, outcome_consumed, created_at_ms, updated_at_ms, ended_at_ms) VALUES ('deletion-probe', ?1, 'root', 'worker', 'helper', 1, 'worker', 'native-child', 'deletion probe task', 1, 'completed', NULL, 'done', 0, 1, 1, 1)",
            [session_id.to_owned()],
        )
        .await?;
    Ok(())
}

async fn count_rows(
    data_dir: &Path,
    table: &str,
    column: &str,
    session_id: &str,
) -> anyhow::Result<i64> {
    db::scalar_count(
        data_dir,
        &format!("SELECT COUNT(*) FROM {table} WHERE {column} = '{session_id}'"),
    )
    .await
}

async fn assert_rows_deleted(data_dir: &Path, session_id: &str) -> anyhow::Result<()> {
    for (table, column) in [
        ("sessions", "logical_session_id"),
        ("session_events", "logical_session_id"),
        ("session_history_checkpoints", "logical_session_id"),
        ("subagent_assignments", "session_id"),
    ] {
        assert_eq!(
            count_rows(data_dir, table, column, session_id).await?,
            0,
            "DELETE /api/sessions left rows in {table}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn delete_session_removes_live_handle_database_rows_and_lease_file() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    world.seed_fake_harness("delete-target", &simple_scenario("delete target"));
    let (mut host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"delete-target","workspace":"project"}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let session_id = created.body["id"].as_str().expect("session id").to_owned();
    insert_deletion_probe_rows(&world.data_dir, &session_id).await?;
    assert_eq!(
        count_rows(
            &world.data_dir,
            "sessions",
            "logical_session_id",
            &session_id
        )
        .await?,
        1,
        "session row was not created"
    );
    let event_rows = count_rows(
        &world.data_dir,
        "session_events",
        "logical_session_id",
        &session_id,
    )
    .await?;
    assert!(event_rows >= 1, "session events were not created");
    assert_eq!(
        count_rows(
            &world.data_dir,
            "session_history_checkpoints",
            "logical_session_id",
            &session_id,
        )
        .await?,
        1,
        "checkpoint probe row was not created"
    );
    assert_eq!(
        count_rows(
            &world.data_dir,
            "subagent_assignments",
            "session_id",
            &session_id
        )
        .await?,
        1,
        "assignment probe row was not created"
    );
    let lease_path = world.data_dir.join("session-leases").join(&session_id);
    wait_for_condition(5, "live session lease creation", || Ok(lease_path.exists())).await?;

    let deleted = client
        .delete(&format!("/api/sessions/{session_id}"))
        .await?;
    assert_eq!(deleted.status, 204, "{deleted:?}");
    assert_rows_deleted(&world.data_dir, &session_id).await?;
    wait_for_condition(5, "session lease unlink", || Ok(!lease_path.exists())).await?;
    let listed = client.get("/api/sessions").await?;
    assert_eq!(listed.status, 200, "{listed:?}");
    assert!(
        !listed
            .body
            .as_array()
            .expect("session list")
            .iter()
            .any(|row| row["id"] == session_id),
        "deleted session remained listed: {listed:?}"
    );

    host.close_stdin();
    let stopped = host.wait_exit(15).await?;
    assert!(
        stopped.success(),
        "host did not shut down cleanly: {}",
        stopped.stderr
    );
    Ok(())
}
