use std::fs::File;
use std::time::SystemTime;

use super::*;
use crate::support::now_ms;

const LARGEST_BYTES: u64 = 32 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

async fn add_old_errors(log: &Connection, count: i64, oldest_ms: i64) -> anyhow::Result<()> {
    log.execute(
        "INSERT INTO program_runs (id, program, version, platform, process_id, started_at_ms)
            VALUES (?1, 'acpc', '0.0.0', 'old', 1, ?2)",
        (format!("old-{oldest_ms}"), oldest_ms),
    )
    .await?;
    log.execute(
        "WITH RECURSIVE numbers (number) AS (
            SELECT 1 UNION ALL SELECT number + 1 FROM numbers WHERE number < ?3
        ) INSERT INTO errors (run_id, component, event, message, details, first_at_ms, last_at_ms, times)
            SELECT ?1, 'old', 'old', number, hex(zeroblob(900)), ?2 + number, ?2 + number, 1
            FROM numbers",
        (format!("old-{oldest_ms}"), oldest_ms, count),
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn the_file_stays_below_its_limit_and_the_oldest_rows_go() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    let first_error = now_ms()? - 2 * DAY_MS;
    add_old_errors(&log, 14_800, first_error).await?;
    log.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").await?;
    drop(log);
    let filled = std::fs::metadata(database(&world))?.len();
    assert!(
        filled > LARGEST_BYTES * 9 / 10 && filled <= LARGEST_BYTES,
        "the test fills the file nearly: {filled}"
    );
    for _ in 0..3 {
        fail_once(&world).await;
    }
    let size = std::fs::metadata(database(&world))?.len();
    assert!(size <= LARGEST_BYTES, "{size} bytes");
    let log = open_log(&world).await?;
    let oldest = number(&log, "SELECT MIN(last_at_ms) FROM errors").await?;
    assert!(oldest > first_error + 1, "the oldest error is still there");
    let old = number(&log, "SELECT COUNT(*) FROM errors WHERE event = 'old'").await?;
    assert!((10_000..14_800).contains(&old), "{old} old errors are left");
    let new = "SELECT COUNT(*) FROM errors WHERE event = 'unexpected_exit'";
    assert_eq!(number(&log, new).await?, 4, "all new errors are stored");
    Ok(())
}

#[tokio::test]
async fn a_full_file_gives_its_oldest_rows_for_new_ones() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    add_old_errors(&log, 18_000, now_ms()? - 2 * DAY_MS).await?;
    log.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").await?;
    let filled = std::fs::metadata(database(&world))?.len();
    assert!(filled > LARGEST_BYTES, "the test overfills it: {filled}");
    fail_once(&world).await;
    let used =
        number(&log, "PRAGMA page_count").await? - number(&log, "PRAGMA freelist_count").await?;
    assert!(
        u64::try_from(used * 4096)? < LARGEST_BYTES,
        "{used} pages are used"
    );
    let new = "SELECT COUNT(*) FROM errors WHERE event = 'unexpected_exit'";
    assert_eq!(number(&log, new).await?, 2);
    Ok(())
}

#[tokio::test]
async fn rows_older_than_thirty_days_go_with_their_run() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    add_old_errors(&log, 5, now_ms()? - 32 * DAY_MS).await?;
    add_old_errors(&log, 5, now_ms()? - 20 * DAY_MS).await?;
    fail_once(&world).await;
    let old = "SELECT COUNT(*) FROM errors WHERE event = 'old'";
    assert_eq!(number(&log, old).await?, 5);
    let runs = "SELECT COUNT(*) FROM program_runs WHERE platform = 'old'";
    assert_eq!(number(&log, runs).await?, 1);
    Ok(())
}

#[tokio::test]
async fn old_error_files_go_after_thirty_days() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let logs = world.data_dir.join("logs");
    std::fs::create_dir_all(&logs)?;
    let files = [
        ("errors.jsonl", 29),
        ("errors.1.jsonl", 31),
        ("errors.2.jsonl", 400),
        ("acpc.jsonl", 400),
    ];
    for (name, days) in files {
        let file = File::create(logs.join(name))?;
        file.set_modified(SystemTime::now() - days * DAY)?;
    }
    fail_once(&world).await;
    let left: Vec<&str> = files
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| logs.join(name).exists())
        .collect();
    assert_eq!(left, ["errors.jsonl", "acpc.jsonl"]);
    Ok(())
}
