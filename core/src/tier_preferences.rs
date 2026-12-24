use acpc_protocol::capabilities::SessionModel;
use acpc_protocol::orchestration::Tier;

use crate::local_events::LocalEventStore;
use crate::orchestration::OrchestrationTier;
use crate::registry::Harness;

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

pub fn protocol_tier(tier: OrchestrationTier) -> Tier {
    match tier {
        OrchestrationTier::Lead => Tier::Lead,
        OrchestrationTier::Middle => Tier::Middle,
        OrchestrationTier::Worker => Tier::Worker,
    }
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
    let model_id = model_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(tier) = tier {
        if let Some(model) = model_id
            && let Ok(Some(level)) = store.get_tier_model_effort(tier, harness_id, model).await
        {
            return Some(level);
        }
        if let Ok(Some(level)) = store
            .get_tier_model_effort(tier, harness_id, DEFAULT_MODEL_EFFORT_KEY)
            .await
        {
            return Some(level);
        }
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

pub async fn resolve_tier_model(
    store: &LocalEventStore,
    harness: &Harness,
    harness_id: &str,
    tier: Tier,
    explicit_model: Option<&str>,
    legacy_tier_model: Option<&str>,
) -> TierModelResolution {
    let explicit = explicit_model
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let legacy = legacy_tier_model
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let tier_preference = store
        .get_tier_preferences(tier, harness_id)
        .await
        .ok()
        .and_then(|values| values.model_id);
    let tier_preference = tier_preference.filter(|value| !value.eq_ignore_ascii_case("default"));
    let legacy = legacy.filter(|value| !value.eq_ignore_ascii_case("default"));
    let harness_default = harness
        .default_model()
        .filter(|value| !value.eq_ignore_ascii_case("default"))
        .map(str::to_owned);
    let (model_id, source) = if let Some(model) = explicit {
        (Some(model), ModelPreferenceSource::ExplicitOverride)
    } else if let Some(model) = tier_preference {
        (Some(model), ModelPreferenceSource::TierPreference)
    } else if let Some(model) = legacy {
        (Some(model), ModelPreferenceSource::LegacyTierDefault)
    } else if let Some(model) = harness_default {
        (Some(model), ModelPreferenceSource::HarnessDefault)
    } else {
        (None, ModelPreferenceSource::NativeCurrent)
    };
    let effort = resolve_model_effort(store, harness_id, model_id.as_deref(), Some(tier)).await;
    TierModelResolution {
        model_id,
        effort,
        source,
    }
}
