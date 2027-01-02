use std::time::{Instant, SystemTime};

use super::*;
use acpc_e2e::host_client::launch_host;
use futures_util::future::join_all;

fn last_change(world: &AcpcWorld) -> anyhow::Result<Vec<(PathBuf, SystemTime, u64)>> {
    let mut files = std::fs::read_dir(world.data_dir.join("logs"))?
        .map(|entry| {
            let entry = entry?;
            let metadata = entry.metadata()?;
            Ok((entry.path(), metadata.modified()?, metadata.len()))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    files.sort();
    Ok(files)
}

#[tokio::test]
async fn short_commands_write_no_log() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    for arguments in [&["--version"][..], &["--help"], &["harness", "list"]] {
        let completed = world.run(arguments, 15).await;
        assert!(completed.success(), "{completed:?}");
    }
    assert!(
        !world.data_dir.join("logs").exists(),
        "a short command wrote a log"
    );
    Ok(())
}

#[tokio::test]
async fn an_idle_host_writes_nothing_after_its_last_record() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, _) = launch_host(&world, true).await?;
    fail_in_host(&client).await?;
    wait_for_exits(&world, 1).await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let log = open_log(&world).await?;
    let requests = "SELECT times FROM hourly_timings WHERE operation = 'http_request'";
    assert_eq!(number(&log, requests).await?, 1);
    drop(log);
    let before = last_change(&world)?;
    tokio::time::sleep(Duration::from_secs(65)).await;
    assert_eq!(last_change(&world)?, before, "the idle host wrote a log");
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    Ok(())
}

#[tokio::test]
async fn repeated_errors_raise_one_count_in_few_writes() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, _) = launch_host(&world, true).await?;
    let started = Instant::now();
    let mut writes = 0;
    let mut before = None;
    for _ in 0..12 {
        fail_in_host(&client).await?;
        let now = last_change(&world).ok();
        writes += u32::from(now != before);
        before = now;
    }
    let took = started.elapsed();
    let errors = wait_for_exits(&world, 12).await?;
    let same = exits(&errors);
    assert_eq!(same.len(), 1, "one row counts all: {errors:?}");
    assert!(same[0]["lasted_ms"].as_i64() > Some(0), "{errors:?}");
    let most = u32::try_from(took.as_secs() / 2 + 2)?;
    assert!(writes <= 2 * most, "{writes} changes in {took:?}");
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    Ok(())
}

#[tokio::test]
async fn an_error_is_stored_within_moments_while_the_program_runs() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (mut host, client, _) = launch_host(&world, true).await?;
    fail_in_host(&client).await?;
    wait_for_exits(&world, 1).await?;
    let log = open_log(&world).await?;
    let running = "SELECT COUNT(*) FROM program_runs WHERE ended_at_ms IS NULL";
    assert_eq!(number(&log, running).await?, 1, "the host still runs");
    host.close_stdin();
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    assert_eq!(number(&log, running).await?, 0, "the host has ended");
    Ok(())
}

#[tokio::test]
async fn the_end_is_stored_after_a_short_wait_for_another_program() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (mut host, client, _) = launch_host(&world, true).await?;
    fail_in_host(&client).await?;
    wait_for_exits(&world, 1).await?;
    let other = open_log(&world).await?;
    other.execute("BEGIN IMMEDIATE", ()).await?;
    host.close_stdin();
    tokio::time::sleep(Duration::from_millis(400)).await;
    other.execute("ROLLBACK", ()).await?;
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    let without_end = "SELECT COUNT(*) FROM program_runs WHERE ended_at_ms IS NULL";
    assert_eq!(number(&other, without_end).await?, 0, "the host has ended");
    Ok(())
}

#[tokio::test]
async fn several_programs_write_at_the_same_time() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (first, first_client, _) = launch_host(&world, true).await?;
    let (second, second_client, _) = launch_host(&world, true).await?;
    let prompts = join_all((0..4).map(|_| Box::pin(fail_once(&world))));
    let (_, one, two) = tokio::join!(
        prompts,
        fail_in_host(&first_client),
        fail_in_host(&second_client)
    );
    one?;
    two?;
    for host in [first, second] {
        let ended = host.wait_exit(15).await?;
        assert!(ended.success(), "{}", ended.stderr);
    }
    let errors = wait_for_exits(&world, 6).await?;
    let runs: std::collections::BTreeSet<_> = exits(&errors)
        .iter()
        .map(|error| error["run_id"].to_string())
        .collect();
    assert_eq!(runs.len(), 6, "each program has its own run: {errors:?}");
    let log = open_log(&world).await?;
    let ended = "SELECT COUNT(*) FROM program_runs WHERE ended_at_ms IS NOT NULL";
    assert_eq!(number(&log, ended).await?, 6);
    Ok(())
}

#[tokio::test]
async fn the_last_write_leaves_its_rows_beside_the_database() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    for run in 1..=3 {
        let before = write_ahead_log_bytes(&world);
        fail_once(&world).await;
        let after = write_ahead_log_bytes(&world);
        assert!(
            after > before,
            "run {run} moved its rows at its end: {before} to {after} bytes"
        );
    }
    wait_for_exits(&world, 3).await?;
    Ok(())
}

#[tokio::test]
async fn a_program_moves_earlier_rows_when_many_are_beside_the_database() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    log.execute(
        "WITH RECURSIVE numbers (number) AS (
            SELECT 1 UNION ALL SELECT number + 1 FROM numbers WHERE number < 1000
        ) INSERT INTO errors (run_id, component, event, message, details, first_at_ms, last_at_ms, times)
            SELECT id, 'old', 'old', number, hex(zeroblob(1500)), started_at_ms, started_at_ms, 1
            FROM program_runs, numbers",
        (),
    )
    .await?;
    let many = write_ahead_log_bytes(&world);
    assert!(many > 2 * 1024 * 1024, "the test leaves too few: {many}");
    fail_once(&world).await;
    let left = write_ahead_log_bytes(&world);
    assert!(
        (1..512 * 1024).contains(&left),
        "{left} of {many} bytes are left"
    );
    drop(log);
    wait_for_exits(&world, 2).await?;
    Ok(())
}

fn write_ahead_log_bytes(world: &AcpcWorld) -> u64 {
    std::fs::metadata(world.data_dir.join("logs/log.db-wal")).map_or(0, |file| file.len())
}
