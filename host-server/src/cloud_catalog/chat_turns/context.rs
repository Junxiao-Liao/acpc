use axum::http::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::index::{
    chat_events_head, ensure_index, load_indexed_exchanges, read_index, validate_index,
};
use crate::cloud_catalog::chat_turns::{derived, routing};
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::strings::{CHAT_NOT_FOUND, REQUESTED_HOSTED_TARGET_UNAVAILABLE};
use crate::hosted_runtime::HostedRuntime;

#[derive(Clone, Debug)]
pub(crate) struct Exchange {
    pub start_seq: i64,
    pub end_seq: i64,
    pub user: String,
    pub answer: String,
    pub is_complete: bool,
}

impl Exchange {
    pub(crate) fn as_history(&self) -> [Value; 2] {
        [
            json!({"role":"user","text":self.user}),
            self.marked(json!({"role":"assistant","text":self.answer})),
        ]
    }

    pub(crate) fn as_quotation(&self) -> Value {
        self.marked(json!({
            "user":self.user,
            "assistant":self.answer,
            "start_seq":self.start_seq,
            "end_seq":self.end_seq,
        }))
    }

    fn marked(&self, mut quoted: Value) -> Value {
        if !self.is_complete
            && let Some(fields) = quoted.as_object_mut()
        {
            fields.insert("incomplete".to_owned(), Value::Bool(true));
        }
        quoted
    }
}

#[derive(Clone)]
pub(crate) struct TurnSnapshot {
    pub instructions: String,
    pub notes: Vec<(String, String)>,
    pub choice: routing::EffectiveTarget,
    pub summary: Option<derived::SummaryRecord>,
    pub budget_profile_hash: String,
    pub budget: crate::hosted_runtime::ModelBudget,
    pub exchanges: Vec<Exchange>,
}

pub(crate) async fn turn_snapshot(
    catalog: &CloudCatalog,
    runtime: &HostedRuntime,
    owner: &str,
    chat: Uuid,
    expected_seq: i64,
) -> Result<TurnSnapshot, ApiError> {
    ensure_index(catalog, owner, chat).await?;
    let key = chat.to_string();
    let mut db = catalog.db();
    let mut transaction = crate::cloud_catalog::store::deferred_transaction(&mut db).await?;
    let (instructions, chat_harness, chat_model, project_harness, project_model, effort, notes) =
        load_control_state(&mut transaction, owner, &key).await?;
    let head = chat_events_head(&mut transaction, owner, &key).await?;
    if head != expected_seq {
        return Err(crate::cloud_catalog::store::stale_cursor());
    }
    let offers = runtime.offers_for(owner);
    let choice = routing::resolve_choice(
        &offers,
        effort,
        chat_harness,
        chat_model,
        project_harness,
        project_model,
    )?;
    let budget = offers
        .targets
        .get(&choice.harness)
        .and_then(|target| target.models.get(&choice.model))
        .ok_or_else(unavailable_target)?;
    let budget_profile_hash = derived::budget_profile_hash(budget);
    let stored = stored_summary(
        &mut transaction,
        owner,
        &key,
        SummaryScope {
            instructions: &instructions,
            notes: &notes,
            budget,
            budget_profile_hash: &budget_profile_hash,
        },
    )
    .await?;
    let covered = stored.as_ref().map_or(0, |summary| summary.covered_seq);
    let index = read_index(&mut transaction, owner, &key).await?;
    validate_index(&index, head)?;
    let boundary_valid = covered == 0 || index.iter().any(|row| row.end_seq == covered);
    if !boundary_valid {
        return Err(unavailable());
    }
    let selected: Vec<_> = index
        .into_iter()
        .filter(|row| row.end_seq > covered)
        .collect();
    let exchanges = if selected.is_empty() {
        Vec::new()
    } else {
        load_indexed_exchanges(&mut transaction, owner, &key, &selected, head).await?
    };
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(TurnSnapshot {
        instructions,
        notes,
        choice,
        summary: stored,
        budget_profile_hash,
        budget: budget.clone(),
        exchanges,
    })
}

pub(crate) async fn chosen_target(
    catalog: &CloudCatalog,
    runtime: &HostedRuntime,
    owner: &str,
    chat: Uuid,
) -> Result<routing::EffectiveTarget, ApiError> {
    let mut db = catalog.db();
    let mut transaction = crate::cloud_catalog::store::deferred_transaction(&mut db).await?;
    let (_, chat_harness, chat_model, project_harness, project_model, effort, _) =
        load_control_state(&mut transaction, owner, &chat.to_string()).await?;
    routing::resolve_choice(
        &runtime.offers_for(owner),
        effort,
        chat_harness,
        chat_model,
        project_harness,
        project_model,
    )
}

fn budget_compatible(
    row: &orm::ChatContextSummaryRow,
    current: &crate::hosted_runtime::ModelBudget,
    current_hash: &str,
) -> bool {
    if row.budget_profile_hash == current_hash {
        return true;
    }
    let context_tokens = usize::try_from(row.budget_context_tokens).unwrap_or(0);
    let reserve_tokens = usize::try_from(row.budget_reserve_tokens).unwrap_or(0);
    row.budget_profile_hash == derived::budget_profile_values(context_tokens, reserve_tokens)
        && derived::expanded_budget_compatible(context_tokens, reserve_tokens, current)
}

fn unavailable_target() -> ApiError {
    ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE)
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
async fn load_control_state(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    key: &str,
) -> Result<
    (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Vec<(String, String)>,
    ),
    ApiError,
> {
    use crate::cloud_catalog::store::{optional_text, text_field};
    let rows = toasty::sql::query(
        "SELECT COALESCE(p.instructions, ''), c.project_id, cs.active_harness, cs.active_model, pd.default_harness, pd.default_model, cp.effort
         FROM chats c
         LEFT JOIN chat_projects p ON p.owner = c.owner AND p.id = c.project_id
         LEFT JOIN chat_settings cs ON cs.owner = c.owner AND cs.chat_id = c.id
         LEFT JOIN project_defaults pd ON pd.owner = c.owner AND pd.project_id = c.project_id
         LEFT JOIN chat_control_preferences cp ON cp.owner = c.owner AND cp.chat_id = c.id
         WHERE c.owner = ?1 AND c.id = ?2",
    )
    .bind(owner.to_owned())
    .bind(key.to_owned())
    .exec(&mut *transaction)
    .await
    .map_err(|_| unavailable())?;
    let row = rows
        .first()
        .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
    let instructions = text_field(row, 0)?;
    let project_id = optional_text(row, 1)?;
    let chat_harness = optional_text(row, 2)?;
    let chat_model = optional_text(row, 3)?;
    let project_harness = optional_text(row, 4)?;
    let project_model = optional_text(row, 5)?;
    let effort = optional_text(row, 6)?.filter(|value| !value.trim().is_empty());
    let notes = match project_id {
        Some(project_id) => {
            let rows = orm::ProjectFileRow::filter(
                orm::ProjectFileRow::fields()
                    .owner()
                    .eq(owner.to_owned())
                    .and(orm::ProjectFileRow::fields().project_id().eq(project_id)),
            )
            .order_by((
                orm::ProjectFileRow::fields().created_at_ms().asc(),
                orm::ProjectFileRow::fields().id().asc(),
            ))
            .exec(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|row| (row.name, row.content))
                .collect()
        }
        None => Vec::new(),
    };
    Ok((
        instructions,
        chat_harness,
        chat_model,
        project_harness,
        project_model,
        effort,
        notes,
    ))
}

struct SummaryScope<'a> {
    instructions: &'a str,
    notes: &'a [(String, String)],
    budget: &'a crate::hosted_runtime::ModelBudget,
    budget_profile_hash: &'a str,
}

async fn stored_summary(
    transaction: &mut toasty::Transaction<'_>,
    owner: &str,
    key: &str,
    scope: SummaryScope<'_>,
) -> Result<Option<derived::SummaryRecord>, ApiError> {
    let SummaryScope {
        instructions,
        notes,
        budget,
        budget_profile_hash,
    } = scope;
    let summary_row = orm::ChatContextSummaryRow::filter(
        orm::ChatContextSummaryRow::fields()
            .owner()
            .eq(owner.to_owned())
            .and(
                orm::ChatContextSummaryRow::fields()
                    .chat_id()
                    .eq(key.to_owned()),
            ),
    )
    .first()
    .exec(&mut *transaction)
    .await
    .map_err(|_| unavailable())?;
    Ok(match summary_row {
        Some(row)
            if row.summary_version == orm::SUMMARY_VERSION
                && row.content_revision_hash
                    == derived::content_revision_hash(instructions, notes, row.covered_seq)
                && budget_compatible(&row, budget, budget_profile_hash) =>
        {
            Some(derived::SummaryRecord {
                covered_seq: row.covered_seq,
                summary: row.summary,
            })
        }
        _ => None,
    })
}
