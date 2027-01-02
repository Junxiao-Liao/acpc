use toasty::Executor;

use super::rows::numbers;
use crate::db::driver::LOG_PAGES;
use crate::db::value_as_i64;

const NEARLY_FULL_PAGES: i64 = LOG_PAGES / 10 * 9;
const PAGES_AFTER_MAKING_ROOM: i64 = LOG_PAGES / 10 * 8;
const PAGES_OF_A_SMALL_LOG: i64 = LOG_PAGES / 2;
const OLDEST_ROWS_REMOVED_AT_ONCE: usize = 1_000;
const MOST_ROUNDS: usize = 200;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const DAYS_KEPT: i64 = 30;
const CPU_PROFILES_KEPT: usize = 10;

const TABLES_BY_TIME: [(&str, &str); 4] = [
    ("errors", "last_at_ms"),
    ("slow_operations", "started_at_ms"),
    ("hourly_timings", "hour_start_ms"),
    ("cpu_profiles", "started_at_ms"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RoomToMake {
    WhenNearlyFull,
    AfterARefusedWrite,
}

pub(super) async fn make_room(
    executor: &mut dyn Executor,
    room: RoomToMake,
    now_ms: Option<i64>,
) -> anyhow::Result<bool> {
    let mut removed = match now_ms {
        Some(now_ms) => remove_expired(executor, start_of_days_kept(now_ms)).await?,
        None => false,
    };
    if room == RoomToMake::WhenNearlyFull
        && number(executor, "PRAGMA page_count").await? <= NEARLY_FULL_PAGES
    {
        return Ok(removed);
    }
    let used = used_pages(executor).await?;
    let most = match room {
        RoomToMake::WhenNearlyFull if used <= NEARLY_FULL_PAGES => return Ok(removed),
        RoomToMake::AfterARefusedWrite if used <= PAGES_OF_A_SMALL_LOG => return Ok(removed),
        RoomToMake::WhenNearlyFull => PAGES_AFTER_MAKING_ROOM,
        RoomToMake::AfterARefusedWrite => PAGES_AFTER_MAKING_ROOM.min(used / 10 * 9),
    };
    for _ in 0..MOST_ROUNDS {
        if used_pages(executor).await? <= most {
            break;
        }
        let Some(time) = time_of_the_oldest_rows(executor).await? else {
            break;
        };
        removed |= remove_until(executor, time).await?;
    }
    Ok(removed)
}

const fn start_of_days_kept(now_ms: i64) -> i64 {
    (now_ms / DAY_MS - DAYS_KEPT) * DAY_MS
}

async fn remove_expired(executor: &mut dyn Executor, kept_from_ms: i64) -> anyhow::Result<bool> {
    let oldest_times = TABLES_BY_TIME
        .map(|(table, time)| format!("(SELECT MIN({time}) FROM {table})"))
        .join(", ");
    let rows = toasty::sql::query(format!("SELECT {oldest_times}"))
        .exec(executor)
        .await?;
    let some_expired = rows
        .iter()
        .filter_map(|row| row.as_record())
        .flat_map(|row| row.fields.iter().filter_map(value_as_i64))
        .any(|oldest| oldest < kept_from_ms);
    if some_expired {
        remove_until(executor, kept_from_ms - 1).await
    } else {
        Ok(false)
    }
}

async fn used_pages(executor: &mut dyn Executor) -> anyhow::Result<i64> {
    Ok(number(executor, "PRAGMA page_count").await?
        - number(executor, "PRAGMA freelist_count").await?)
}

async fn number(executor: &mut dyn Executor, sql: &str) -> anyhow::Result<i64> {
    let rows = toasty::sql::query(sql).exec(executor).await?;
    Ok(rows
        .first()
        .and_then(numbers)
        .map_or(0, |[number]: [i64; 1]| number))
}

async fn time_of_the_oldest_rows(executor: &mut dyn Executor) -> anyhow::Result<Option<i64>> {
    let mut times = Vec::new();
    for (table, time) in TABLES_BY_TIME {
        let rows = toasty::sql::query(format!(
            "SELECT {time} FROM {table} ORDER BY {time} LIMIT {OLDEST_ROWS_REMOVED_AT_ONCE}"
        ))
        .exec(executor)
        .await?;
        times.extend(rows.iter().filter_map(numbers).map(|[time]: [i64; 1]| time));
    }
    times.sort_unstable();
    Ok(times
        .get(OLDEST_ROWS_REMOVED_AT_ONCE - 1)
        .or_else(|| times.last())
        .copied())
}

async fn remove_until(executor: &mut dyn Executor, last_time_ms: i64) -> anyhow::Result<bool> {
    let mut removed = 0;
    for (table, time) in TABLES_BY_TIME {
        removed += toasty::sql::statement(format!("DELETE FROM {table} WHERE {time} <= ?1"))
            .bind(last_time_ms)
            .exec(executor)
            .await?;
    }
    Ok(removed > 0)
}

pub(super) async fn remove_older_profiles(executor: &mut dyn Executor) -> anyhow::Result<bool> {
    let removed = toasty::sql::statement(format!(
        "DELETE FROM cpu_profiles WHERE id NOT IN (
            SELECT id FROM cpu_profiles ORDER BY id DESC LIMIT {CPU_PROFILES_KEPT}
        )"
    ))
    .exec(executor)
    .await?;
    Ok(removed > 0)
}

pub(super) async fn remove_runs_without_rows(executor: &mut dyn Executor) -> anyhow::Result<()> {
    let without_rows = TABLES_BY_TIME
        .map(|(table, _)| {
            format!("NOT EXISTS (SELECT 1 FROM {table} WHERE run_id = program_runs.id)")
        })
        .join(" AND ");
    toasty::sql::statement(format!("DELETE FROM program_runs WHERE {without_rows}"))
        .exec(executor)
        .await?;
    Ok(())
}
