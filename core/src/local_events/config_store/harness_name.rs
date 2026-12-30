use acpc_protocol::events::Event;
use anyhow::ensure;
use rust_i18n::t;

use super::transactions::{delete_harness_row, write_harness};
use super::validate_harness;
use crate::local_events::database::{
    EncodedEvent, LocalEventStore, append_events, immediate_transaction,
};
use crate::local_events::orm;
use crate::registry::Harness;
use crate::strings::registry::{HARNESS_NAME_TAKEN, HARNESS_NOT_REGISTERED};

#[derive(Debug)]
pub struct HarnessNameTaken(pub String);

impl std::fmt::Display for HarnessNameTaken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(t!(HARNESS_NAME_TAKEN, id = self.0).as_ref())
    }
}

impl std::error::Error for HarnessNameTaken {}

#[derive(Debug)]
pub struct HarnessNotFound(pub String);

impl std::fmt::Display for HarnessNotFound {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(t!(HARNESS_NOT_REGISTERED, id = self.0).as_ref())
    }
}

impl std::error::Error for HarnessNotFound {}

const CONVERSATIONS_OF_HARNESSES: &str =
    "SELECT bound.logical_session_id, bound.payload, sessions.cwd
FROM session_events AS bound
JOIN sessions ON sessions.logical_session_id = bound.logical_session_id
WHERE bound.kind = 'harness_bound'
    AND bound.seq = (
        SELECT MAX(seq) FROM session_events
        WHERE logical_session_id = bound.logical_session_id AND kind = 'harness_bound'
    )";

const COLUMNS_THAT_NAME_A_HARNESS: [(&str, &str); 14] = [
    ("harness_models", "harness_id"),
    ("harness_effort_options", "harness_id"),
    ("harness_model_effort_options", "harness_id"),
    ("harness_model_effort_probes", "harness_id"),
    ("harness_model_effort", "harness_id"),
    ("tier_model_preferences", "harness_id"),
    ("tier_model_effort", "harness_id"),
    ("tier_candidates", "harness_id"),
    ("concurrency_limits", "harness_id"),
    ("fusion_profile_candidates", "harness_id"),
    ("fusion_profiles", "lead_harness_id"),
    ("local_settings", "lead_harness_id"),
    ("local_settings", "handoff_summarize_harness_id"),
    ("subagent_assignments", "harness_id"),
];

impl LocalEventStore {
    pub async fn save_harness_under_free_name(
        &self,
        previous_name: Option<&str>,
        name: &str,
        harness: &Harness,
    ) -> anyhow::Result<()> {
        if previous_name == Some(name) {
            return self.upsert_harness(name, harness).await;
        }
        validate_harness(name, harness)?;
        let previous_name = previous_name.map(str::to_owned);
        let name = name.to_owned();
        let harness = harness.clone();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            if let Some(previous) = previous_name.as_deref() {
                let exists = orm::HarnessRow::filter_by_harness_id(previous.to_owned())
                    .first()
                    .exec(&mut transaction)
                    .await?
                    .is_some();
                ensure!(exists, HarnessNotFound(previous.to_owned()));
            }
            let taken = orm::HarnessRow::filter_by_harness_id(name.clone())
                .first()
                .exec(&mut transaction)
                .await?
                .is_some();
            ensure!(!taken, HarnessNameTaken(name.clone()));
            write_harness(&mut transaction, &name, harness).await?;
            if let Some(previous_name) = previous_name {
                move_conversations(&mut transaction, &previous_name, &name).await?;
                rename_assigned_candidates(&mut transaction, &previous_name, &name).await?;
                point_to_new_name(&mut transaction, &previous_name, &name).await?;
                delete_harness_row(&mut transaction, previous_name).await?;
            }
            transaction.commit().await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }
}

async fn point_to_new_name(
    executor: &mut dyn toasty::Executor,
    previous_name: &str,
    name: &str,
) -> anyhow::Result<()> {
    for (table, column) in COLUMNS_THAT_NAME_A_HARNESS {
        toasty::sql::statement(format!(
            "UPDATE {table} SET {column} = ?1 WHERE {column} = ?2"
        ))
        .bind(name.to_owned())
        .bind(previous_name.to_owned())
        .exec(&mut *executor)
        .await?;
    }
    Ok(())
}

async fn move_conversations(
    executor: &mut dyn toasty::Executor,
    previous_name: &str,
    name: &str,
) -> anyhow::Result<()> {
    let rows = toasty::sql::query(CONVERSATIONS_OF_HARNESSES)
        .exec(&mut *executor)
        .await?;
    for row in &rows {
        let [Some(session), Some(payload), Some(folder)] = texts_of(row) else {
            continue;
        };
        let Ok(Event::HarnessBound {
            harness_id,
            native_session_id,
            cwd,
            model_id,
            ..
        }) = serde_json::from_str(&payload)
        else {
            continue;
        };
        if harness_id != previous_name {
            continue;
        }
        let bound = EncodedEvent::new(Event::HarnessBound {
            harness_id: name.to_owned(),
            native_session_id,
            cwd: cwd.or(Some(folder)),
            model_id,
            context_owed: None,
        })?;
        append_events(&mut *executor, &session, &[bound]).await?;
    }
    Ok(())
}

async fn rename_assigned_candidates(
    executor: &mut dyn toasty::Executor,
    previous_name: &str,
    name: &str,
) -> anyhow::Result<()> {
    let rows = toasty::sql::query(
        "SELECT DISTINCT candidate FROM subagent_assignments WHERE harness_id = ?1",
    )
    .bind(previous_name)
    .exec(&mut *executor)
    .await?;
    for row in &rows {
        let [Some(candidate)] = texts_of(row) else {
            continue;
        };
        let Some(rest) = candidate.strip_prefix(previous_name) else {
            continue;
        };
        toasty::sql::statement(
            "UPDATE subagent_assignments SET candidate = ?1 WHERE candidate = ?2 AND harness_id = ?3",
        )
        .bind(format!("{name}{rest}"))
        .bind(candidate.as_str())
        .bind(previous_name)
        .exec(&mut *executor)
        .await?;
    }
    Ok(())
}

fn texts_of<const COLUMNS: usize>(row: &toasty::stmt::Value) -> [Option<String>; COLUMNS] {
    std::array::from_fn(|column| {
        row.as_record()
            .and_then(|record| record.fields.get(column))
            .and_then(crate::db::value_as_string)
    })
}
