use super::*;
use acpc_e2e::db_fixtures::user_version_of;
use acpc_e2e::host_client::{launch_host, launch_host_with_env};
use acpc_e2e::waiting::LOG_WAIT_VARIABLE;

const SHIPPED_LOG_WAIT: &str = "1";
const LONGER_THAN_THE_HOST_TRIES: Duration = Duration::from_secs(2);

async fn run_with_the_shipped_wait(world: &AcpcWorld, harness: &str) -> Completed {
    let mut command = world.command();
    command
        .env(LOG_WAIT_VARIABLE, SHIPPED_LOG_WAIT)
        .current_dir(&world.workspace)
        .args(["--harness", harness, "--prompt", "a question"]);
    run_capture(&mut command, 30).await
}

async fn assert_runs_go_on(world: &AcpcWorld) {
    let completed = run_with_the_shipped_wait(world, WORKING).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "an answer", "{completed:?}");
    assert!(
        !completed.stderr.contains("log.db") && !completed.stderr.contains("database"),
        "the person is told about the log: {completed:?}"
    );
    assert_failed(&run_with_the_shipped_wait(world, BROKEN).await);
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
    let environment = [(LOG_WAIT_VARIABLE, SHIPPED_LOG_WAIT.to_owned())];
    let (host, client, _) = launch_host_with_env(&world, true, &environment).await?;
    let other = open_log(&world).await?;
    other.execute("BEGIN IMMEDIATE", ()).await?;
    fail_in_host(&client).await?;
    assert_runs_go_on(&world).await;
    tokio::time::sleep(LONGER_THAN_THE_HOST_TRIES).await;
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
    wait_until("the host to let go of the log", async || {
        Ok(std::fs::remove_file(database(&world))?)
    })
    .await?;
    fail_in_host(&client).await?;
    let errors = wait_for_exits(&world, 1).await?;
    assert_eq!(exits(&errors).len(), 1, "{errors:?}");
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    Ok(())
}
