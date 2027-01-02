use std::collections::HashMap;

use toasty::Executor;
use toasty::stmt::Value;
use toasty_core::schema::db::Type;

use super::records::{
    CpuProfile, ErrorRecord, HourlyTiming, LogRecords, SlowOperation, TimingTotals,
};
use crate::db::{value_as_i64, value_as_string};

pub(super) async fn save_run(
    executor: &mut dyn Executor,
    records: &LogRecords<'_>,
) -> anyhow::Result<()> {
    let run = records.run;
    toasty::sql::statement(
        "INSERT INTO program_runs (
            id, program, version, platform, process_id, started_at_ms, ended_at_ms, dropped_records
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ON CONFLICT (id) DO UPDATE SET
            ended_at_ms = excluded.ended_at_ms, dropped_records = excluded.dropped_records",
    )
    .bind(run.id.as_str())
    .bind(run.program)
    .bind(run.version)
    .bind(run.platform.as_str())
    .bind(run.process_id)
    .bind(run.started_at_ms)
    .bind_typed(
        records.ended_at_ms.map_or(Value::Null, Value::I64),
        Type::Integer(8),
    )
    .bind(records.dropped_records)
    .exec(executor)
    .await?;
    Ok(())
}

pub(super) async fn save_error(
    executor: &mut dyn Executor,
    run_id: &str,
    error: &ErrorRecord,
) -> anyhow::Result<()> {
    let known = toasty::sql::query(
        "SELECT id, times FROM errors
        WHERE run_id = ?1 AND component = ?2 AND event = ?3 AND message = ?4 AND session_id IS ?5
        ORDER BY id DESC LIMIT 1",
    )
    .bind(run_id)
    .bind(error.component.as_str())
    .bind(error.event.as_str())
    .bind(error.message.as_str())
    .bind_typed(nullable_text(error.session_id.as_deref()), Type::Text)
    .exec(executor)
    .await?;
    if let Some([id, times]) = known.first().and_then(numbers) {
        toasty::sql::statement("UPDATE errors SET last_at_ms = ?1, times = ?2 WHERE id = ?3")
            .bind(error.last_at_ms)
            .bind(times.saturating_add(error.times))
            .bind(id)
            .exec(executor)
            .await?;
        return Ok(());
    }
    toasty::sql::statement(
        "INSERT INTO errors (
            run_id, component, event, message, session_id, details, first_at_ms, last_at_ms, times
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(run_id)
    .bind(error.component.as_str())
    .bind(error.event.as_str())
    .bind(error.message.as_str())
    .bind_typed(nullable_text(error.session_id.as_deref()), Type::Text)
    .bind_typed(nullable_text(error.details.as_deref()), Type::Text)
    .bind(error.first_at_ms)
    .bind(error.last_at_ms)
    .bind(error.times)
    .exec(executor)
    .await?;
    Ok(())
}

pub(super) async fn save_hourly_timings(
    executor: &mut dyn Executor,
    run_id: &str,
    timings: &[HourlyTiming],
) -> anyhow::Result<()> {
    let Some(first_hour_ms) = timings.iter().map(|timing| timing.hour_start_ms).min() else {
        return Ok(());
    };
    let earlier = hourly_totals_from(executor, run_id, first_hour_ms).await?;
    let rows = vec!["(?, ?, ?, ?, ?, ?, ?)"; timings.len()].join(", ");
    let replacement = toasty::sql::statement(format!(
        "INSERT OR REPLACE INTO hourly_timings (
            run_id, hour_start_ms, operation, times, failures, total_us, longest_us
        ) VALUES {rows}"
    ));
    timings
        .iter()
        .fold(replacement, |replacement, timing| {
            let totals = earlier
                .get(&(timing.hour_start_ms, timing.operation.to_owned()))
                .copied()
                .unwrap_or_default()
                .with(timing.totals);
            replacement
                .bind(run_id)
                .bind(timing.hour_start_ms)
                .bind(timing.operation)
                .bind(totals.times)
                .bind(totals.failures)
                .bind(totals.total_us)
                .bind(totals.longest_us)
        })
        .exec(executor)
        .await?;
    Ok(())
}

async fn hourly_totals_from(
    executor: &mut dyn Executor,
    run_id: &str,
    first_hour_ms: i64,
) -> anyhow::Result<HashMap<(i64, String), TimingTotals>> {
    let rows = toasty::sql::query(
        "SELECT operation, hour_start_ms, times, failures, total_us, longest_us
        FROM hourly_timings WHERE run_id = ?1 AND hour_start_ms >= ?2",
    )
    .bind(run_id)
    .bind(first_hour_ms)
    .exec(executor)
    .await?;
    Ok(rows.iter().filter_map(hourly_total).collect())
}

fn hourly_total(row: &Value) -> Option<((i64, String), TimingTotals)> {
    let (operation, numbers) = row.as_record()?.fields.split_first()?;
    let numbers: Vec<i64> = numbers.iter().map(value_as_i64).collect::<Option<_>>()?;
    let [hour_start_ms, times, failures, total_us, longest_us] = numbers.try_into().ok()?;
    Some((
        (hour_start_ms, value_as_string(operation)?),
        TimingTotals {
            times,
            failures,
            total_us,
            longest_us,
        },
    ))
}

pub(super) async fn save_slow_operation(
    executor: &mut dyn Executor,
    run_id: &str,
    slow: &SlowOperation,
) -> anyhow::Result<()> {
    toasty::sql::statement(
        "INSERT INTO slow_operations (
            run_id, operation, subject, session_id, started_at_ms, duration_ms, failed
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(run_id)
    .bind(slow.operation)
    .bind_typed(nullable_text(slow.subject.as_deref()), Type::Text)
    .bind_typed(nullable_text(slow.session_id.as_deref()), Type::Text)
    .bind(slow.started_at_ms)
    .bind(slow.duration_ms)
    .bind(i64::from(slow.failed))
    .exec(executor)
    .await?;
    Ok(())
}

pub(super) async fn save_cpu_profile(
    executor: &mut dyn Executor,
    run_id: &str,
    profile: &CpuProfile,
) -> anyhow::Result<()> {
    toasty::sql::statement(
        "INSERT INTO cpu_profiles (
            run_id, started_at_ms, duration_ms, samples_per_second, samples, stacks
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(run_id)
    .bind(profile.started_at_ms)
    .bind(profile.duration_ms)
    .bind(profile.samples_per_second)
    .bind(profile.samples)
    .bind(profile.stacks.as_str())
    .exec(executor)
    .await?;
    Ok(())
}

pub(super) fn numbers<const COUNT: usize>(row: &Value) -> Option<[i64; COUNT]> {
    let fields = row.as_record()?.fields.iter();
    let numbers: Vec<i64> = fields.map(value_as_i64).collect::<Option<_>>()?;
    numbers.try_into().ok()
}

fn nullable_text(text: Option<&str>) -> Value {
    text.map_or(Value::Null, Value::from)
}
