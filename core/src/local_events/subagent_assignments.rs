use std::collections::HashSet;

use acpc_protocol::events::Event;
use acpc_protocol::orchestration::FailureKind;
use anyhow::anyhow;

use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;
use crate::research::RESEARCH_SCOPE;

pub(crate) const STATUS_RUNNING: &str = "running";
pub(crate) const STATUS_COMPLETED: &str = "completed";
pub(crate) const STATUS_FAILED: &str = "failed";
pub(crate) const STATUS_CANCELLED: &str = "cancelled";
pub(crate) const STATUS_ORPHANED: &str = "orphaned";

#[derive(Clone, Debug)]
pub(crate) struct SubagentAssignmentRecord {
    pub handle: String,
    pub session_id: String,
    pub parent_scope: String,
    pub tier: String,
    pub worker_name: String,
    pub spawn_seq: u64,
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub candidate: Option<String>,
    pub native_session_id: Option<String>,
    pub task_text: String,
    pub attempt: u64,
    pub status: String,
    pub failure_kind: Option<String>,
    pub last_summary: Option<String>,
    pub outcome_consumed: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub elapsed_ms: Option<i64>,
}

pub(crate) struct AssignmentEnding<'a> {
    pub status: &'a str,
    pub failure_kind: Option<&'a str>,
    pub last_summary: &'a str,
    pub outcome_consumed: bool,
    pub elapsed_ms: u64,
}

pub(crate) struct AssignmentPlace {
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub candidate: String,
}

impl SubagentAssignmentRecord {
    pub(crate) fn working_time_ms(&self) -> u64 {
        let stored = self.elapsed_ms.unwrap_or_else(|| {
            self.ended_at_ms
                .unwrap_or(self.updated_at_ms)
                .saturating_sub(self.created_at_ms)
        });
        u64::try_from(stored).unwrap_or(0)
    }

    pub(crate) fn terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            STATUS_COMPLETED | STATUS_FAILED | STATUS_CANCELLED | STATUS_ORPHANED
        )
    }

    pub(crate) fn resumable(&self) -> bool {
        matches!(
            self.status.as_str(),
            STATUS_FAILED | STATUS_CANCELLED | STATUS_ORPHANED
        )
    }
}

impl LocalEventStore {
    pub(crate) async fn subagent_handle_exists(&self, handle: &str) -> anyhow::Result<bool> {
        let mut db = self.db();
        Ok(assignment_by_handle(&mut db, handle).await?.is_some())
    }

    pub(crate) async fn load_subagent_assignment(
        &self,
        session_id: &str,
        handle: &str,
    ) -> anyhow::Result<Option<SubagentAssignmentRecord>> {
        let mut db = self.db();
        let Some(record) = assignment_by_handle(&mut db, handle).await? else {
            return Ok(None);
        };
        Ok((record.session_id == session_id).then_some(record))
    }

    pub(crate) async fn unconsumed_subagent_assignments(
        &self,
        session_id: &str,
        parent_scope: &str,
    ) -> anyhow::Result<Vec<SubagentAssignmentRecord>> {
        let mut db = self.db();
        let rows = orm::SubagentAssignmentRow::filter(
            orm::SubagentAssignmentRow::fields()
                .session_id()
                .eq(session_id.to_owned())
                .and(
                    orm::SubagentAssignmentRow::fields()
                        .parent_scope()
                        .eq(parent_scope.to_owned()),
                )
                .and(
                    orm::SubagentAssignmentRow::fields()
                        .outcome_consumed()
                        .eq(false),
                ),
        )
        .order_by(orm::SubagentAssignmentRow::fields().created_at_ms().asc())
        .exec(&mut db)
        .await?;
        Ok(rows
            .into_iter()
            .map(record_from_row)
            .filter(SubagentAssignmentRecord::terminal)
            .collect())
    }

    pub(crate) async fn running_subagent_assignments(
        &self,
        session_id: &str,
    ) -> anyhow::Result<Vec<SubagentAssignmentRecord>> {
        let mut db = self.db();
        let rows = orm::SubagentAssignmentRow::filter(
            orm::SubagentAssignmentRow::fields()
                .session_id()
                .eq(session_id.to_owned())
                .and(
                    orm::SubagentAssignmentRow::fields()
                        .status()
                        .eq(STATUS_RUNNING.to_owned()),
                ),
        )
        .order_by(orm::SubagentAssignmentRow::fields().created_at_ms().asc())
        .exec(&mut db)
        .await?;
        Ok(rows.into_iter().map(record_from_row).collect())
    }

    pub(crate) async fn bind_subagent_native_session(
        &self,
        handle: &str,
        native_session_id: &str,
    ) -> anyhow::Result<bool> {
        let handle = handle.to_owned();
        let native_session_id = native_session_id.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let Some(mut record) = assignment_by_handle(&mut transaction, &handle).await? else {
                transaction.rollback().await?;
                return Ok(false);
            };
            record.native_session_id = Some(native_session_id);
            record.updated_at_ms = now_ms()?;
            upsert_assignment_record(&mut transaction, &record).await?;
            transaction.commit().await?;
            Ok(true)
        })
        .await
    }

    pub(crate) async fn continue_subagent_assignment(
        &self,
        handle: &str,
        place: AssignmentPlace,
    ) -> anyhow::Result<()> {
        let handle = handle.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let Some(mut record) = assignment_by_handle(&mut transaction, &handle).await? else {
                return Ok(transaction.rollback().await?);
            };
            if record.harness_id != place.harness_id {
                record.native_session_id = None;
            }
            record.harness_id = place.harness_id;
            record.model_id = place.model_id;
            record.effort = place.effort;
            record.candidate = Some(place.candidate);
            record.attempt = record.attempt.saturating_add(1);
            record.updated_at_ms = now_ms()?;
            upsert_assignment_record(&mut transaction, &record).await?;
            transaction.commit().await?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn finish_subagent_assignment(
        &self,
        handle: &str,
        ending: AssignmentEnding<'_>,
    ) -> anyhow::Result<bool> {
        let handle = handle.to_owned();
        let status = ending.status.to_owned();
        let failure_kind = ending.failure_kind.map(str::to_owned);
        let last_summary = ending.last_summary.to_owned();
        let outcome_consumed = ending.outcome_consumed;
        let elapsed_ms = i64::try_from(ending.elapsed_ms).unwrap_or(i64::MAX);
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let Some(mut record) = assignment_by_handle(&mut transaction, &handle).await? else {
                transaction.rollback().await?;
                return Ok(false);
            };
            let timestamp = now_ms()?;
            record.status = status;
            record.failure_kind = failure_kind;
            record.last_summary = Some(last_summary);
            record.outcome_consumed = outcome_consumed;
            record.updated_at_ms = timestamp;
            record.ended_at_ms = Some(timestamp);
            record.elapsed_ms = Some(elapsed_ms);
            upsert_assignment_record(&mut transaction, &record).await?;
            transaction.commit().await?;
            Ok(true)
        })
        .await
    }

    pub(crate) async fn mark_subagent_outcomes_consumed(
        &self,
        handles: &[String],
    ) -> anyhow::Result<()> {
        if handles.is_empty() {
            return Ok(());
        }
        let handles = handles.to_vec();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            mark_outcomes_consumed_tx(&mut transaction, &handles).await?;
            transaction.commit().await?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn settle_research_assignments(&self, session_id: &str) -> anyhow::Result<()> {
        let session_id = session_id.to_owned();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            settle_research_assignments_tx(&mut transaction, &session_id).await?;
            transaction.commit().await?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn child_orchestration_events(
        &self,
        session_id: &str,
        handle: &str,
    ) -> anyhow::Result<Vec<Event>> {
        self.flush_pending_writes().await?;
        let mut db = self.db();
        let scoped = format!("%\"session_id\":\"{handle}\"%");
        let terminal = format!("%\"sessionId\":\"{handle}\"%");
        let sender = format!("%\"senderSessionId\":\"{handle}\"%");
        let rows = toasty::sql::query(
            "SELECT payload FROM session_events WHERE logical_session_id = ?1 AND kind = 'orchestration_update' AND (payload LIKE ?2 OR payload LIKE ?3 OR payload LIKE ?4) ORDER BY seq DESC LIMIT 2048",
        )
        .bind(session_id)
        .bind(scoped)
        .bind(terminal)
        .bind(sender)
        .exec(&mut db)
        .await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in &rows {
            let payload = row
                .as_record()
                .and_then(|record| record.fields.first())
                .and_then(crate::db::value_as_string)
                .ok_or_else(|| anyhow!("stored orchestration event payload is not text"))?;
            if let Ok(event) = serde_json::from_str::<Event>(&payload) {
                events.push(event);
            }
        }
        events.reverse();
        Ok(events)
    }
}

pub(crate) async fn orphan_running_assignments_tx(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
    summary: impl Fn(&SubagentAssignmentRecord) -> String,
) -> anyhow::Result<Vec<SubagentAssignmentRecord>> {
    let rows = orm::SubagentAssignmentRow::filter(
        orm::SubagentAssignmentRow::fields()
            .session_id()
            .eq(session_id.to_owned())
            .and(
                orm::SubagentAssignmentRow::fields()
                    .status()
                    .eq(STATUS_RUNNING.to_owned()),
            ),
    )
    .exec(&mut *executor)
    .await?;
    let timestamp = now_ms()?;
    let mut orphaned = Vec::with_capacity(rows.len());
    for row in rows {
        let mut record = record_from_row(row);
        STATUS_ORPHANED.clone_into(&mut record.status);
        record.failure_kind = Some(FailureKind::HarnessLost.as_str().to_owned());
        record.last_summary = Some(summary(&record));
        record.outcome_consumed = false;
        record.elapsed_ms = Some(record.updated_at_ms.saturating_sub(record.created_at_ms));
        record.updated_at_ms = timestamp;
        record.ended_at_ms = Some(timestamp);
        upsert_assignment_record(&mut *executor, &record).await?;
        orphaned.push(record);
    }
    Ok(orphaned)
}

pub(crate) async fn settle_research_assignments_tx(
    executor: &mut dyn toasty::Executor,
    session_id: &str,
) -> anyhow::Result<Vec<String>> {
    let rows = toasty::sql::query(
        "SELECT handle, parent_scope FROM subagent_assignments WHERE session_id = ?1",
    )
    .bind(session_id)
    .exec(&mut *executor)
    .await?;
    let assignments = rows
        .iter()
        .map(|row| {
            let mut fields = row
                .as_record()
                .into_iter()
                .flat_map(|record| record.fields.iter())
                .filter_map(crate::db::value_as_string);
            fields.next().zip(fields.next())
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| anyhow!("stored assignment handle is not text"))?;
    let leads: HashSet<&str> = assignments
        .iter()
        .filter(|(_, scope)| scope.starts_with(RESEARCH_SCOPE))
        .map(|(handle, _)| handle.as_str())
        .collect();
    let handles: Vec<String> = assignments
        .iter()
        .filter(|(handle, scope)| leads.contains(handle.as_str()) || leads.contains(scope.as_str()))
        .map(|(handle, _)| handle.clone())
        .collect();
    mark_outcomes_consumed_tx(executor, &handles).await?;
    Ok(handles)
}

async fn mark_outcomes_consumed_tx(
    executor: &mut dyn toasty::Executor,
    handles: &[String],
) -> anyhow::Result<()> {
    let timestamp = now_ms()?;
    for handle in handles {
        toasty::sql::statement(
            "UPDATE subagent_assignments SET outcome_consumed = 1, updated_at_ms = ?1 WHERE handle = ?2 AND outcome_consumed = 0",
        )
        .bind(timestamp)
        .bind(handle.clone())
        .exec(&mut *executor)
        .await?;
    }
    Ok(())
}

pub(crate) async fn assignment_by_handle(
    executor: &mut dyn toasty::Executor,
    handle: &str,
) -> anyhow::Result<Option<SubagentAssignmentRecord>> {
    let row = orm::SubagentAssignmentRow::filter_by_handle(handle.to_owned())
        .first()
        .exec(executor)
        .await?;
    Ok(row.map(record_from_row))
}

pub(crate) async fn upsert_assignment_record(
    executor: &mut dyn toasty::Executor,
    record: &SubagentAssignmentRecord,
) -> anyhow::Result<()> {
    orm::SubagentAssignmentRow::upsert_by_handle(record.handle.clone())
        .session_id(record.session_id.clone())
        .parent_scope(record.parent_scope.clone())
        .tier(record.tier.clone())
        .worker_name(record.worker_name.clone())
        .spawn_seq(i64::try_from(record.spawn_seq).unwrap_or(i64::MAX))
        .harness_id(record.harness_id.clone())
        .model_id(record.model_id.clone())
        .effort(record.effort.clone())
        .candidate(record.candidate.clone())
        .native_session_id(record.native_session_id.clone())
        .task_text(record.task_text.clone())
        .attempt(i64::try_from(record.attempt).unwrap_or(i64::MAX))
        .status(record.status.clone())
        .failure_kind(record.failure_kind.clone())
        .last_summary(record.last_summary.clone())
        .outcome_consumed(record.outcome_consumed)
        .created_at_ms(record.created_at_ms)
        .updated_at_ms(record.updated_at_ms)
        .ended_at_ms(record.ended_at_ms)
        .elapsed_ms(record.elapsed_ms)
        .exec(executor)
        .await?;
    Ok(())
}

pub(crate) fn record_from_row(row: orm::SubagentAssignmentRow) -> SubagentAssignmentRecord {
    SubagentAssignmentRecord {
        handle: row.handle,
        session_id: row.session_id,
        parent_scope: row.parent_scope,
        tier: row.tier,
        worker_name: row.worker_name,
        spawn_seq: u64::try_from(row.spawn_seq).unwrap_or(0),
        harness_id: row.harness_id,
        model_id: row.model_id,
        effort: row.effort,
        candidate: row.candidate,
        native_session_id: row.native_session_id,
        task_text: row.task_text,
        attempt: u64::try_from(row.attempt).unwrap_or(1).max(1),
        status: row.status,
        failure_kind: row.failure_kind,
        last_summary: row.last_summary,
        outcome_consumed: row.outcome_consumed,
        created_at_ms: row.created_at_ms,
        updated_at_ms: row.updated_at_ms,
        ended_at_ms: row.ended_at_ms,
        elapsed_ms: row.elapsed_ms,
    }
}
