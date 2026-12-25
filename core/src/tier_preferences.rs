use acpc_protocol::capabilities::SessionModel;
use acpc_protocol::orchestration::Tier;

use crate::local_events::LocalEventStore;
use crate::registry::{Harness, TierCandidate};

pub const DEFAULT_MODEL_EFFORT_KEY: &str = "";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelPreferenceSource {
    ExplicitOverride,
    TierPreference,
    LegacyTierDefault,
    HarnessDefault,
    NativeCurrent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierModelResolution {
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub source: ModelPreferenceSource,
}

pub async fn clear_placeholder_default_model(
    store: &LocalEventStore,
    harness_id: &str,
    configured_default: Option<&str>,
    models: &[SessionModel],
    current_model: Option<&str>,
) {
    if configured_default != Some("default") || models.iter().any(|model| model.id == "default") {
        return;
    }
    let replacement =
        current_model.filter(|current| models.iter().any(|model| model.id == *current));
    let _ = store
        .set_harness_default_model(harness_id, replacement)
        .await;
}

pub async fn resolve_model_effort(
    store: &LocalEventStore,
    harness_id: &str,
    model_id: Option<&str>,
    tier: Option<Tier>,
) -> Option<String> {
    let model_id = model_id.map(str::trim).filter(|value| !value.is_empty());
    if let Some(tier) = tier
        && let Some(level) = remembered_tier_effort(store, tier, harness_id, model_id).await
    {
        return Some(level);
    }
    if let Some(model) = model_id
        && let Ok(Some(level)) = store.get_model_effort(harness_id, model).await
    {
        return Some(level);
    }
    store
        .get_model_effort(harness_id, DEFAULT_MODEL_EFFORT_KEY)
        .await
        .ok()
        .flatten()
}

async fn remembered_tier_effort(
    store: &LocalEventStore,
    tier: Tier,
    harness_id: &str,
    model_id: Option<&str>,
) -> Option<String> {
    for key in model_id.into_iter().chain([DEFAULT_MODEL_EFFORT_KEY]) {
        if let Ok(Some(level)) = store.get_tier_model_effort(tier, harness_id, key).await {
            return Some(level);
        }
    }
    None
}

pub async fn resolve_lead_model(
    store: &LocalEventStore,
    harness: &Harness,
    harness_id: &str,
    explicit_model: Option<&str>,
    saved_model: Option<&str>,
) -> TierModelResolution {
    let remembered = store
        .get_tier_preferences(Tier::Lead, harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let choices = [
        (
            named_model(explicit_model),
            ModelPreferenceSource::ExplicitOverride,
        ),
        (
            chosen_model(remembered.as_deref()),
            ModelPreferenceSource::TierPreference,
        ),
        (
            chosen_model(saved_model),
            ModelPreferenceSource::LegacyTierDefault,
        ),
        (
            chosen_model(harness.default_model()),
            ModelPreferenceSource::HarnessDefault,
        ),
    ];
    let (model_id, source) = first_model(choices);
    let effort =
        resolve_model_effort(store, harness_id, model_id.as_deref(), Some(Tier::Lead)).await;
    TierModelResolution {
        model_id,
        effort,
        source,
    }
}

pub async fn remembered_candidate(
    store: &LocalEventStore,
    tier: Tier,
    harness_id: &str,
    explicit_model: Option<String>,
) -> TierCandidate {
    let model_id = match named_model(explicit_model.as_deref()) {
        Some(model) => Some(model),
        None => store
            .get_tier_preferences(tier, harness_id)
            .await
            .ok()
            .and_then(|values| chosen_model(values.model_id.as_deref())),
    };
    let effort = remembered_tier_effort(store, tier, harness_id, model_id.as_deref()).await;
    TierCandidate::new(harness_id)
        .with_model(model_id)
        .with_effort(effort)
}

pub async fn resolve_candidate(
    store: &LocalEventStore,
    harness: &Harness,
    candidate: &TierCandidate,
) -> TierModelResolution {
    let (model_id, source) = first_model([
        (
            named_model(candidate.model_id.as_deref()),
            ModelPreferenceSource::TierPreference,
        ),
        (
            chosen_model(harness.default_model()),
            ModelPreferenceSource::HarnessDefault,
        ),
    ]);
    let effort = match candidate.effort.clone() {
        Some(effort) => Some(effort),
        None => resolve_model_effort(store, &candidate.harness_id, model_id.as_deref(), None).await,
    };
    TierModelResolution {
        model_id,
        effort,
        source,
    }
}

fn first_model(
    choices: impl IntoIterator<Item = (Option<String>, ModelPreferenceSource)>,
) -> (Option<String>, ModelPreferenceSource) {
    choices
        .into_iter()
        .find(|(model, _)| model.is_some())
        .unwrap_or((None, ModelPreferenceSource::NativeCurrent))
}

fn named_model(model: Option<&str>) -> Option<String> {
    model
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn chosen_model(model: Option<&str>) -> Option<String> {
    named_model(model).filter(|value| !value.eq_ignore_ascii_case("default"))
}
