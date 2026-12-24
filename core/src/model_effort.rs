use acpc_protocol::capabilities::SessionConfigChoice;
use acpc_protocol::orchestration::Tier;
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::session::Session;
use crate::tier_preferences::{DEFAULT_MODEL_EFFORT_KEY, resolve_model_effort};

pub async fn record_model_effort_options(
    store: &LocalEventStore,
    harness_id: &str,
    model_id: &str,
    options: Vec<SessionConfigChoice>,
) {
    let _ = store
        .replace_harness_model_effort_options(harness_id, model_id, options.clone())
        .await;
    if !options.is_empty() {
        let _ = store
            .replace_harness_effort_options(harness_id, options)
            .await;
    }
}

pub async fn record_session_model_effort_options(
    session: &Session,
    store: &LocalEventStore,
    harness_id: &str,
) {
    let options = session
        .controls()
        .thought_level_option()
        .and_then(|option| option.select_options().map(<[SessionConfigChoice]>::to_vec))
        .unwrap_or_default();
    if let Some(model_id) = session.controls().current_model.clone() {
        record_model_effort_options(store, harness_id, &model_id, options).await;
    } else if !options.is_empty() {
        let _ = store
            .replace_harness_effort_options(harness_id, options)
            .await;
    }
}

pub async fn apply_thought_level_if_available(session: &mut Session, level: &str) -> bool {
    let available = session
        .controls()
        .thought_level_option()
        .is_some_and(|option| option.has_select_value(level));
    if !available {
        return false;
    }
    session.set_thought_level(level).await.is_ok()
}

pub async fn restore_remembered_thought_level_for_tier(
    session: &mut Session,
    store: &LocalEventStore,
    harness_id: &str,
    requested_model: Option<&str>,
    tier: Option<Tier>,
) {
    let Some(option) = session.controls().thought_level_option().cloned() else {
        return;
    };
    let model_id = requested_model
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| session.controls().current_model.clone());
    let saved = resolve_model_effort(store, harness_id, model_id.as_deref(), tier).await;
    let Some(saved) = saved else {
        return;
    };
    if !option.has_select_value(&saved) || option.current_value_str() == Some(saved.as_str()) {
        return;
    }
    let _ = session.set_thought_level(&saved).await;
}

pub async fn persist_remembered_thought_level(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    level: &str,
) {
    let Ok(binding) = store.latest_binding(logical_session_id).await else {
        return;
    };
    let preference_model = store
        .get_tier_preferences(Tier::Lead, &binding.harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let model_id = session
        .controls()
        .current_model
        .clone()
        .or(preference_model)
        .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    let _ = store
        .set_model_effort(&binding.harness_id, &model_id, level)
        .await;
    let _ = store
        .set_tier_model_effort(Tier::Lead, &binding.harness_id, &model_id, level)
        .await;
}
