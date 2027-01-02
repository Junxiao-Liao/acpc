mod records;
mod room;
mod rows;
mod schema;

use std::path::Path;
use std::time::{Duration, Instant};

pub(crate) use records::{
    CpuProfile, ErrorRecord, HourlyTiming, LogRecords, ProgramRun, SlowOperation, TimingTotals,
};
use toasty_core::driver::operation::TransactionMode;

use super::connect::open_log_file;
use super::failures::{RetriesWhileInUse, database_is_full};
use room::{RoomToMake, make_room, remove_older_profiles, remove_runs_without_rows};

const PATIENCE_WITH_OTHER_PROGRAMS: Duration = Duration::from_millis(500);
const MOST_BYTES_LEFT_AT_THE_END: u64 = 2 * 1024 * 1024;

pub(crate) async fn save(path: &Path, records: &LogRecords<'_>) -> anyhow::Result<()> {
    let started = Instant::now();
    let mut retries = RetriesWhileInUse::default();
    loop {
        let saved = save_once(path, records).await;
        match retries.delay_after(&saved) {
            Some(delay) if started.elapsed() < PATIENCE_WITH_OTHER_PROGRAMS => {
                tokio::time::sleep(delay).await;
            }
            _ => return saved,
        }
    }
}

async fn save_once(path: &Path, records: &LogRecords<'_>) -> anyhow::Result<()> {
    let mut db = open_log_file(path, &schema::MIGRATION_PLAN).await?;
    if records.ended_at_ms.is_none() || write_ahead_log_bytes(path) > MOST_BYTES_LEFT_AT_THE_END {
        move_earlier_records_into_the_database(&mut db).await;
    }
    match write(&mut db, records).await {
        Err(error) if database_is_full(&error) => {
            remove_oldest(&mut db).await?;
            write(&mut db, records).await
        }
        written => written,
    }
}

async fn write(db: &mut toasty::Db, records: &LogRecords<'_>) -> anyhow::Result<()> {
    let mut transaction = begin(db).await?;
    let mut removed = make_room(
        &mut transaction,
        RoomToMake::WhenNearlyFull,
        Some(records.now_ms),
    )
    .await?;
    rows::save_run(&mut transaction, records).await?;
    for error in records.errors {
        rows::save_error(&mut transaction, &records.run.id, error).await?;
    }
    for timing in records.hourly_timings {
        rows::save_hourly_timing(&mut transaction, &records.run.id, timing).await?;
    }
    for operation in records.slow_operations {
        rows::save_slow_operation(&mut transaction, &records.run.id, operation).await?;
    }
    if let Some(profile) = records.cpu_profile {
        rows::save_cpu_profile(&mut transaction, &records.run.id, profile).await?;
        removed |= remove_older_profiles(&mut transaction).await?;
    }
    if removed {
        remove_runs_without_rows(&mut transaction).await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn move_earlier_records_into_the_database(db: &mut toasty::Db) {
    let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .exec(db)
        .await;
}

fn write_ahead_log_bytes(database: &Path) -> u64 {
    let mut write_ahead_log = database.as_os_str().to_owned();
    write_ahead_log.push("-wal");
    std::fs::metadata(write_ahead_log).map_or(0, |metadata| metadata.len())
}

async fn remove_oldest(db: &mut toasty::Db) -> anyhow::Result<()> {
    let mut transaction = begin(db).await?;
    make_room(&mut transaction, RoomToMake::AfterARefusedWrite, None).await?;
    transaction.commit().await?;
    Ok(())
}

async fn begin(db: &mut toasty::Db) -> anyhow::Result<toasty::Transaction<'_>> {
    Ok(db
        .transaction_builder()
        .mode(TransactionMode::Immediate)
        .begin()
        .await?)
}
