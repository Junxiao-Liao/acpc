use axum::http::StatusCode;
use serde::Serialize;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::orm;
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::store::writer::{CatalogWrite, CatalogWriter, TurnWrite};
use crate::cloud_catalog::strings::{CHAT_NOT_FOUND, REQUESTED_HOSTED_TARGET_UNAVAILABLE};
use crate::hosted_runtime::{HostedRuntime, Offers};

#[derive(Clone)]
pub(crate) struct EffectiveTarget {
    pub harness: String,
    pub model: String,
    pub source: &'static str,
    pub effort: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct TargetsResponse {
    pub targets: Vec<TargetInfo>,
    pub harness: Option<String>,
    pub model: Option<String>,
    pub source: Option<&'static str>,
    pub effort: Option<String>,
    pub effort_options: Vec<EffortChoice>,
    pub current_effort: Option<String>,
}

#[derive(Serialize, Clone)]
pub(crate) struct EffortChoice {
    pub value: String,
    pub name: String,
}

#[derive(Serialize)]
pub(crate) struct TargetInfo {
    pub harness: String,
    pub models: Vec<String>,
    pub default_model: String,
}

pub(crate) fn targets_response(
    offers: &Offers,
    effective: Option<&EffectiveTarget>,
    discovered: Option<(Vec<EffortChoice>, Option<String>)>,
) -> TargetsResponse {
    let targets = offers
        .targets
        .iter()
        .filter(|(_, target)| !target.models.is_empty())
        .map(|(name, target)| TargetInfo {
            harness: name.clone(),
            models: target.models.keys().cloned().collect(),
            default_model: target.default_model.clone(),
        })
        .collect();
    let (effort_options, current_effort) = discovered.unwrap_or((Vec::new(), None));
    TargetsResponse {
        targets,
        harness: effective.map(|choice| choice.harness.clone()),
        model: effective.map(|choice| choice.model.clone()),
        source: effective.map(|choice| choice.source),
        effort: effective.and_then(|choice| choice.effort.clone()),
        effort_options,
        current_effort,
    }
}

pub(crate) fn parse_effort_options(encoded: &str) -> Vec<EffortChoice> {
    let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(encoded) else {
        return Vec::new();
    };
    values
        .iter()
        .filter_map(|item| {
            let value = item.get("value")?.as_str()?.to_owned();
            let name = item
                .get("name")
                .and_then(|name| name.as_str())
                .unwrap_or(&value)
                .to_owned();
            Some(EffortChoice { value, name })
        })
        .collect()
}

pub(crate) async fn effective_target(
    catalog: &CloudCatalog,
    runtime: &HostedRuntime,
    owner: &str,
    chat: Uuid,
) -> Result<EffectiveTarget, ApiError> {
    let mut db = catalog.db();
    let rows = toasty::sql::query(
        "SELECT cs.active_harness, cs.active_model, pd.default_harness, pd.default_model, cp.effort
         FROM chats c
         LEFT JOIN chat_settings cs ON cs.owner = c.owner AND cs.chat_id = c.id
         LEFT JOIN project_defaults pd ON pd.owner = c.owner AND pd.project_id = c.project_id
         LEFT JOIN chat_control_preferences cp ON cp.owner = c.owner AND cp.chat_id = c.id
         WHERE c.owner = ?1 AND c.id = ?2",
    )
    .bind(owner.to_owned())
    .bind(chat.to_string())
    .exec(&mut db)
    .await
    .map_err(|_| unavailable())?;
    let row = rows
        .first()
        .ok_or(ApiError(StatusCode::NOT_FOUND, CHAT_NOT_FOUND))?;
    let chat_harness = crate::cloud_catalog::store::optional_text(row, 0)?;
    let chat_model = crate::cloud_catalog::store::optional_text(row, 1)?;
    let project_harness = crate::cloud_catalog::store::optional_text(row, 2)?;
    let project_model = crate::cloud_catalog::store::optional_text(row, 3)?;
    let effort = crate::cloud_catalog::store::optional_text(row, 4)?
        .filter(|value| !value.trim().is_empty());
    resolve_choice(
        &runtime.offers_for(owner),
        effort,
        chat_harness,
        chat_model,
        project_harness,
        project_model,
    )
}

pub(crate) fn resolve_choice(
    offers: &Offers,
    effort: Option<String>,
    chat_harness: Option<String>,
    chat_model: Option<String>,
    project_harness: Option<String>,
    project_model: Option<String>,
) -> Result<EffectiveTarget, ApiError> {
    let (harness, model, source) = if chat_harness.is_some() {
        (chat_harness, chat_model, "chat")
    } else if project_harness.is_some() || project_model.is_some() {
        (project_harness, project_model, "project")
    } else {
        (None, None, "host")
    };
    let (harness, _, model) = offers
        .with_model(harness.as_deref(), model.as_deref())
        .ok_or_else(unavailable_target)?;
    Ok(EffectiveTarget {
        harness: harness.to_owned(),
        model: model.to_owned(),
        source,
        effort,
    })
}

pub(crate) async fn commit_switch(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
    harness: &str,
    model: &str,
) -> Result<(), ApiError> {
    let (owner, harness, model) = (owner.to_owned(), harness.to_owned(), model.to_owned());
    catalog
        .write(|reply| {
            CatalogWrite::Turn(TurnWrite::SwitchTarget {
                owner,
                chat,
                harness,
                model,
                reply,
            })
        })
        .await
}

pub(crate) async fn write_switch(
    writer: &CatalogWriter,
    owner: String,
    chat: Uuid,
    harness: String,
    model: String,
) -> Result<(), ApiError> {
    let mut db = writer.db();
    orm::ChatSettingRow::upsert_by_owner_and_chat_id(owner.clone(), chat.to_string())
        .active_harness(harness)
        .active_model(Some(model))
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
    writer.notices.notify_owner(&owner);
    Ok(())
}

fn unavailable_target() -> ApiError {
    ApiError(StatusCode::CONFLICT, REQUESTED_HOSTED_TARGET_UNAVAILABLE)
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
