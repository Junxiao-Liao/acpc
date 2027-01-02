use std::time::Instant;

use super::*;
use acpc_e2e::db_fixtures::user_version_of;
use acpc_e2e::host_client::launch_host;

const LONGEST_RUN: Duration = Duration::from_secs(5);

async fn assert_runs_go_on(world: &AcpcWorld) {
    let started = Instant::now();
    let completed = world.prompt(WORKING, "a question").await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "an answer", "{completed:?}");
    assert!(
        !completed.stderr.contains("log.db") && !completed.stderr.contains("database"),
        "the person is told about the log: {completed:?}"
    );
    fail_once(world).await;
    let took = started.elapsed();
    assert!(took < LONGEST_RUN * 2, "two runs took {took:?}");
}

#[tokio::test]
async fn a_full_disk_stops_only_the_log() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    let runs = "SELECT COUNT(*) FROM program_runs";
    let before = number(&log, runs).await?;
    log.execute(
        "CREATE TRIGGER disk_is_full BEFORE INSERT ON program_runs
            BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
        (),
    )
    .await?;
    assert_runs_go_on(&world).await;
    assert_eq!(
        number(&log, runs).await?,
        before,
        "no new run could be stored"
    );
    log.execute("DROP TRIGGER disk_is_full", ()).await?;
    fail_once(&world).await;
    assert_eq!(number(&log, runs).await?, before + 1, "the log goes on");
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn a_read_only_folder_stops_only_the_log() -> anyhow::Result<()> {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    let world = world_with_harnesses();
    let logs = world.data_dir.join("logs");
    std::fs::create_dir_all(&logs)?;
    set_permissions(&logs, Permissions::from_mode(0o500))?;
    assert_runs_go_on(&world).await;
    set_permissions(&logs, Permissions::from_mode(0o700))?;
    assert!(
        logged_errors(&world.data_dir).await?.is_empty(),
        "nothing could be stored"
    );
    fail_once(&world).await;
    wait_for_exits(&world, 1).await?;
    Ok(())
}

#[tokio::test]
async fn a_damaged_or_newer_file_is_left_alone() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    log.execute_batch("PRAGMA user_version = 99").await?;
    drop(log);
    assert_runs_go_on(&world).await;
    assert_eq!(user_version_of(&database(&world)).await?, 99);
    wait_for_exits(&world, 1).await?;

    let damaged = b"this is no database".repeat(1_000);
    std::fs::write(database(&world), &damaged)?;
    assert_runs_go_on(&world).await;
    assert!(
        std::fs::read(database(&world))? == damaged,
        "the damaged file was changed"
    );
    Ok(())
}

#[tokio::test]
async fn a_locked_log_keeps_its_records_for_the_next_write() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let (host, client, _) = launch_host(&world, true).await?;
    let other = open_log(&world).await?;
    other.execute("BEGIN IMMEDIATE", ()).await?;
    fail_in_host(&client).await?;
    assert_runs_go_on(&world).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(exits(&logged_errors(&world.data_dir).await?).len(), 1);
    other.execute("ROLLBACK", ()).await?;
    fail_in_host(&client).await?;
    let errors = wait_for_exits(&world, 3).await?;
    assert_eq!(exits(&errors)[1]["times"], 2, "{errors:?}");
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    Ok(())
}

#[tokio::test]
async fn a_deleted_log_starts_again() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    std::fs::remove_file(database(&world))?;
    fail_once(&world).await;
    wait_for_exits(&world, 1).await?;

    let (host, client, _) = launch_host(&world, true).await?;
    fail_in_host(&client).await?;
    wait_for_exits(&world, 2).await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    std::fs::remove_file(database(&world))?;
    fail_in_host(&client).await?;
    let errors = wait_for_exits(&world, 1).await?;
    assert_eq!(exits(&errors).len(), 1, "{errors:?}");
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    Ok(())
}
