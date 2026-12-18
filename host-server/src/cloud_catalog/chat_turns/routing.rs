use axum::http::StatusCode;
use serde::Serialize;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::store::CloudCatalog;
use crate::hosted_runtime::HostedRuntime;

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
    runtime: &HostedRuntime,
    effective: Option<&EffectiveTarget>,
    discovered: Option<(Vec<EffortChoice>, Option<String>)>,
) -> Result<TargetsResponse, ApiError> {
    let mut targets = Vec::new();
    for name in runtime.target_names() {
        let (_, target) = runtime
            .target(Some(&name))
            .map_err(|_| unavailable_target())?;
        targets.push(TargetInfo {
            harness: name,
            models: target.models.keys().cloned().collect(),
            default_model: target.default_model.clone(),
        });
    }
    let (effort_options, current_effort) = discovered.unwrap_or((Vec::new(), None));
    Ok(TargetsResponse {
        targets,
        harness: effective.map(|choice| choice.harness.clone()),
        model: effective.map(|choice| choice.model.clone()),
        source: effective.map(|choice| choice.source),
        effort: effective.and_then(|choice| choice.effort.clone()),
        effort_options,
        current_effort,
    })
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
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let mut rows = connection
        .query(
            "SELECT cs.active_harness, cs.active_model, pd.default_harness, pd.default_model, cp.effort
             FROM chats c
             LEFT JOIN chat_settings cs ON cs.owner = c.owner AND cs.chat_id = c.id
             LEFT JOIN project_defaults pd ON pd.owner = c.owner AND pd.project_id = c.project_id
             LEFT JOIN chat_control_preferences cp ON cp.owner = c.owner AND cp.chat_id = c.id
             WHERE c.owner = ?1 AND c.id = ?2",
            turso::params![owner.to_owned(), chat.to_string()],
        )
        .await
        .map_err(|_| unavailable())?;
    let row = rows
        .next()
        .await
        .map_err(|_| unavailable())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "cloud chat not found"))?;
    let chat_harness = text(&row, 0)?;
    let chat_model = text(&row, 1)?;
    let project_harness = text(&row, 2)?;
    let project_model = text(&row, 3)?;
    let effort = text(&row, 4)?.filter(|value| !value.trim().is_empty());
    let (harness, model, source) = if let Some(harness) = chat_harness {
        (harness, chat_model, "chat")
    } else if project_harness.is_some() || project_model.is_some() {
        let host = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        let harness = project_harness.unwrap_or(host);
        (harness, project_model, "project")
    } else {
        let harness = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        (harness, None, "host")
    };
    let (_, target) = runtime
        .target(Some(&harness))
        .map_err(|_| unavailable_target())?;
    let model = match model {
        Some(model) if target.models.contains_key(&model) => model,
        Some(_) => return Err(unavailable_target()),
        None if source == "chat" => target.default_model.clone(),
        None => target.default_model.clone(),
    };
    Ok(EffectiveTarget {
        harness,
        model,
        source,
        effort,
    })
}

pub(crate) fn resolve_choice(
    runtime: &HostedRuntime,
    effort: Option<String>,
    chat_harness: Option<String>,
    chat_model: Option<String>,
    project_harness: Option<String>,
    project_model: Option<String>,
) -> Result<EffectiveTarget, ApiError> {
    let (harness, model, source) = if let Some(harness) = chat_harness {
        (harness, chat_model, "chat")
    } else if project_harness.is_some() || project_model.is_some() {
        let host = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        (project_harness.unwrap_or(host), project_model, "project")
    } else {
        let host = runtime
            .target(None)
            .map_err(|_| unavailable_target())?
            .0
            .to_owned();
        (host, None, "host")
    };
    let (_, target) = runtime
        .target(Some(&harness))
        .map_err(|_| unavailable_target())?;
    let model = match model {
        Some(model) if target.models.contains_key(&model) => model,
        Some(_) => return Err(unavailable_target()),
        None => target.default_model.clone(),
    };
    Ok(EffectiveTarget {
        harness,
        model,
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
    native_session_id: &str,
) -> Result<(), ApiError> {
    let _guard = catalog.writer.lock().await;
    let mut connection = catalog.connection().await.map_err(|_| unavailable())?;
    connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
    let transaction = connection.transaction().await.map_err(|_| unavailable())?;
    transaction
        .execute(
            "INSERT INTO chat_settings (owner, chat_id, active_harness, active_model) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(owner, chat_id) DO UPDATE SET active_harness = excluded.active_harness, active_model = excluded.active_model",
            turso::params![owner.to_owned(), chat.to_string(), harness.to_owned(), model.to_owned()],
        )
        .await
        .map_err(|_| unavailable())?;
    transaction
        .execute(
            "INSERT INTO chat_switch_bindings (owner, chat_id, harness, model, native_session_id, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(owner, chat_id) DO UPDATE SET harness = excluded.harness, model = excluded.model, native_session_id = excluded.native_session_id, updated_at_ms = excluded.updated_at_ms",
            turso::params![
                owner.to_owned(),
                chat.to_string(),
                harness.to_owned(),
                model.to_owned(),
                native_session_id.to_owned(),
                crate::cloud_catalog::store::now_ms()
            ],
        )
        .await
        .map_err(|_| unavailable())?;
    transaction.commit().await.map_err(|_| unavailable())?;
    catalog.notify_owner(owner);
    Ok(())
}

fn text(row: &turso::Row, index: usize) -> Result<Option<String>, ApiError> {
    crate::cloud_catalog::store::optional_text(row, index)
}

fn unavailable_target() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "requested hosted target is unavailable",
    )
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
