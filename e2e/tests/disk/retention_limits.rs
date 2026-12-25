use super::support::*;

async fn limits(world: &AcpcWorld, arguments: &[&str]) -> String {
    let arguments = [&["config", "storage"], arguments].concat();
    let shown = world.run(&arguments, 15).await;
    assert!(
        shown.success(),
        "config storage failed: {}\n{}",
        shown.stderr,
        shown.stdout
    );
    shown.stdout
}

#[tokio::test]
async fn history_limits_are_shown_changed_and_switched_off_from_the_command_line()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let shown = limits(&world, &[]).await;
    assert_eq!(
        shown.lines().collect::<Vec<_>>(),
        [
            "Sessions kept: 200",
            "Days kept: 90",
            "History size in MiB: 512"
        ]
    );
    let changed = limits(&world, &["--max-sessions", "1000", "--max-db-mib", "2048"]).await;
    assert_eq!(
        changed.lines().collect::<Vec<_>>(),
        [
            "Updated history limits.",
            "Sessions kept: 1000",
            "Days kept: 90",
            "History size in MiB: 2048"
        ]
    );
    let unlimited = limits(
        &world,
        &[
            "--max-sessions",
            "0",
            "--max-age-days",
            "0",
            "--max-db-mib",
            "0",
        ],
    )
    .await;
    assert_eq!(
        unlimited.lines().collect::<Vec<_>>(),
        [
            "Updated history limits.",
            "Sessions kept: no limit",
            "Days kept: no limit",
            "History size in MiB: no limit"
        ]
    );
    let store = db::open_store(&world.data_dir).await?;
    let session = Uuid::new_v4();
    store.create(session, "/tmp/kept-history").await?;
    drop(store);
    let connection = db::connect(&world.data_dir).await?;
    connection
        .execute(
            "UPDATE sessions SET created_at_ms = 1, last_activity_ms = 1 WHERE logical_session_id = ?1",
            vec![turso::Value::Text(session.to_string())],
        )
        .await?;
    drop(connection);
    let store = db::open_store(&world.data_dir).await?;
    store.run_retention_maintenance().await?;
    assert!(
        store.exists(session).await?,
        "history was deleted while every limit was off"
    );
    drop(store);
    limits(&world, &["--max-age-days", "30"]).await;
    let store = db::open_store(&world.data_dir).await?;
    store.run_retention_maintenance().await?;
    assert!(
        !store.exists(session).await?,
        "a session beyond the configured age was kept"
    );
    Ok(())
}
