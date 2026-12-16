use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::session::Session;

pub async fn restore_remembered_thought_level(
    session: &mut Session,
    store: &LocalEventStore,
    harness_id: &str,
    requested_model: Option<&str>,
) {
    let Some(option) = session.controls().thought_level_option().cloned() else {
        return;
    };
    let model_id = session.controls().current_model.clone().or_else(|| {
        requested_model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    });
    let Some(model_id) = model_id else {
        return;
    };
    let Ok(Some(saved)) = store.get_model_effort(harness_id, &model_id).await else {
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
    let Some(model_id) = session.controls().current_model.clone() else {
        return;
    };
    let Ok(binding) = store.latest_binding(logical_session_id).await else {
        return;
    };
    let _ = store
        .set_model_effort(&binding.harness_id, &model_id, level)
        .await;
}
