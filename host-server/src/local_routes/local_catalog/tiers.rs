use std::collections::BTreeMap;

use acpc_core::LocalSettings;
use acpc_core::tier_preferences::{TierModelResolution, resolve_candidate, resolve_lead_model};
use acpc_protocol::orchestration::Tier;

use super::{
    DEFAULT_MODEL_EFFORT_KEY, Deserialize, DetailedError, EFFORT_PREFERENCE_SAVE_FAILED,
    EMPTY_TIER_CHANGE, Harness, HostState, Json, JsonRejection, PREFERENCE_SAVE_FAILED,
    PREFERENCES_UNAVAILABLE, REGISTRY_UNAVAILABLE, SETTINGS_UNAVAILABLE, State, StatusCode,
    TIER_HARNESS_MISMATCH, TIER_HARNESS_NOT_CONFIGURED, TIER_HAS_SEVERAL_CANDIDATES,
    TIER_NOT_ACTIVE, TIER_PREFERENCES_CHANGED, UNKNOWN_TIER, UNKNOWN_TIER_MODEL, Value, json,
    json_body, t,
};

#[derive(Deserialize)]
pub(crate) struct SetTierPreferencesRequest {
    tier: String,
    harness_id: String,
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    model_id: Option<String>,
    #[serde(default)]
    thought_level: Option<String>,
}

fn tier_configured_harness(
    settings: &LocalSettings,
    harnesses: &BTreeMap<String, Harness>,
    tier: Tier,
) -> Option<String> {
    if tier == Tier::Lead {
        return settings
            .lead_harness
            .as_deref()
            .filter(|id| harnesses.contains_key(*id))
            .or_else(|| harnesses.keys().next().map(String::as_str))
            .map(str::to_owned);
    }
    let candidates = settings.active_orchestration()?.candidates(tier).to_vec();
    candidates
        .into_iter()
        .next()
        .map(|candidate| candidate.harness_id)
}

fn tier_topology_active(settings: &LocalSettings, tier: Tier) -> bool {
    tier == Tier::Lead
        || settings
            .active_orchestration()
            .is_some_and(|orchestration| !orchestration.candidates(tier).is_empty())
}

async fn effective_model(
    state: &HostState,
    settings: &LocalSettings,
    harness: &Harness,
    harness_id: &str,
    tier: Tier,
) -> Option<TierModelResolution> {
    if tier == Tier::Lead {
        let saved = settings.lead_model.as_deref();
        return Some(resolve_lead_model(&state.store, harness, harness_id, None, saved).await);
    }
    let orchestration = settings.active_orchestration()?;
    let candidate = orchestration.candidates(tier).first()?;
    Some(resolve_candidate(&state.store, harness, candidate).await)
}

fn tier_has_several_candidates(settings: &LocalSettings, tier: Tier) -> bool {
    settings
        .active_orchestration()
        .is_some_and(|orchestration| orchestration.candidates(tier).len() > 1)
}

pub(crate) async fn tier_targets(
    State(state): State<HostState>,
) -> Result<Json<Value>, DetailedError> {
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    let mut targets = Vec::new();
    for tier in [Tier::Lead, Tier::Middle, Tier::Worker] {
        let active = tier_topology_active(&settings, tier);
        let harness_id = tier_configured_harness(&settings, &harnesses, tier);
        let mut target = json!({
            "tier": tier.as_str(),
            "active": active,
            "harness_id": harness_id,
        });
        if let Some(harness_id) = harness_id.as_deref() {
            let saved = state
                .store
                .get_tier_preferences(tier, harness_id)
                .await
                .unwrap_or(acpc_core::TierPreferenceValues {
                    model_id: None,
                    effort: None,
                    revision: 0,
                });
            let resolution = match harnesses.get(harness_id) {
                Some(harness) => {
                    effective_model(&state, &settings, harness, harness_id, tier).await
                }
                None => None,
            };
            let choices = state
                .store
                .list_harness_models(harness_id)
                .await
                .unwrap_or_default();
            if let Some(map) = target.as_object_mut() {
                map.insert("model_id".to_owned(), json!(saved.model_id));
                map.insert("effort".to_owned(), json!(saved.effort));
                map.insert("revision".to_owned(), json!(saved.revision));
                map.insert(
                    "effective_model".to_owned(),
                    json!(resolution.as_ref().and_then(|value| value.model_id.clone())),
                );
                map.insert(
                    "effective_effort".to_owned(),
                    json!(resolution.as_ref().and_then(|value| value.effort.clone())),
                );
                map.insert(
                    "source".to_owned(),
                    json!(
                        resolution
                            .as_ref()
                            .map(|value| format!("{:?}", value.source))
                    ),
                );
                map.insert("model_choices".to_owned(), json!(choices));
            }
        }
        targets.push(target);
    }
    Ok(Json(json!({ "targets": targets })))
}

pub(crate) async fn set_tier_preferences_route(
    State(state): State<HostState>,
    body: Result<Json<SetTierPreferencesRequest>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let body = json_body(body)?;
    let tier = Tier::parse(body.tier.trim())
        .ok_or_else(|| DetailedError::message(StatusCode::BAD_REQUEST, UNKNOWN_TIER))?;
    let harnesses = state.store.list_harnesses().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, REGISTRY_UNAVAILABLE)
    })?;
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    if !tier_topology_active(&settings, tier) {
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            TIER_NOT_ACTIVE,
        ));
    }
    let configured = tier_configured_harness(&settings, &harnesses, tier)
        .ok_or_else(|| DetailedError::message(StatusCode::CONFLICT, TIER_HARNESS_NOT_CONFIGURED))?;
    if tier_has_several_candidates(&settings, tier) {
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            TIER_HAS_SEVERAL_CANDIDATES,
        ));
    }
    if body.harness_id.trim() != configured {
        return Err(DetailedError::message(
            StatusCode::CONFLICT,
            TIER_HARNESS_MISMATCH,
        ));
    }
    let model = body
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let effort = body
        .thought_level
        .as_deref()
        .map(str::trim)
        .map(str::to_owned);
    if model.is_none() && effort.is_none() {
        return Err(DetailedError::message(
            StatusCode::BAD_REQUEST,
            EMPTY_TIER_CHANGE,
        ));
    }
    if let Some(model) = model.as_deref() {
        let cached = state
            .store
            .list_harness_models(&configured)
            .await
            .unwrap_or_default();
        if !cached.is_empty() && !cached.iter().any(|entry| entry.id == model) {
            return Err(DetailedError::message(
                StatusCode::BAD_REQUEST,
                UNKNOWN_TIER_MODEL,
            ));
        }
    }
    let saved_before = state
        .store
        .get_tier_preferences(tier, &configured)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE)
        })?;
    persist_tier_change(
        &state,
        TierChange {
            tier,
            configured: &configured,
            model,
            effort,
            expected_revision: body.expected_revision,
            saved_before: &saved_before,
        },
    )
    .await?;
    let saved = state
        .store
        .get_tier_preferences(tier, &configured)
        .await
        .map_err(|_| {
            DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PREFERENCES_UNAVAILABLE)
        })?;
    Ok(Json(json!({
        "tier": tier.as_str(),
        "harness_id": configured,
        "model_id": saved.model_id,
        "effort": saved.effort,
        "revision": saved.revision,
    })))
}

struct TierChange<'a> {
    tier: Tier,
    configured: &'a str,
    model: Option<String>,
    effort: Option<String>,
    expected_revision: Option<i64>,
    saved_before: &'a acpc_core::TierPreferenceValues,
}

async fn persist_tier_change(
    state: &HostState,
    change: TierChange<'_>,
) -> Result<(), DetailedError> {
    let TierChange {
        tier,
        configured,
        model,
        effort,
        expected_revision,
        saved_before,
    } = change;
    let outcome: Result<(), DetailedError> = async {
        match model {
            Some(model) => {
                state
                    .store
                    .set_tier_preferences(
                        tier,
                        configured,
                        Some(&model),
                        effort.as_deref(),
                        expected_revision,
                    )
                    .await
                    .map_err(|error| {
                        DetailedError::message(
                            StatusCode::CONFLICT,
                            t!(PREFERENCE_SAVE_FAILED, error = error).into_owned(),
                        )
                    })?;
                Ok(())
            }
            None => {
                let Some(effort) = effort else {
                    return Err(DetailedError::message(
                        StatusCode::BAD_REQUEST,
                        EMPTY_TIER_CHANGE,
                    ));
                };
                let target_model = saved_before
                    .model_id
                    .clone()
                    .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
                if expected_revision.is_some_and(|expected| expected != saved_before.revision) {
                    return Err(DetailedError::message(
                        StatusCode::CONFLICT,
                        TIER_PREFERENCES_CHANGED,
                    ));
                }
                if effort.is_empty() {
                    state
                        .store
                        .set_tier_preferences(
                            tier,
                            configured,
                            saved_before.model_id.as_deref(),
                            Some(effort.as_str()),
                            expected_revision,
                        )
                        .await
                        .map_err(|error| {
                            DetailedError::message(
                                StatusCode::CONFLICT,
                                t!(PREFERENCE_SAVE_FAILED, error = error).into_owned(),
                            )
                        })?;
                } else {
                    state
                        .store
                        .set_tier_model_effort(tier, configured, &target_model, &effort)
                        .await
                        .map_err(|_| {
                            DetailedError::message(
                                StatusCode::CONFLICT,
                                EFFORT_PREFERENCE_SAVE_FAILED,
                            )
                        })?;
                }
                Ok(())
            }
        }
    }
    .await;
    outcome
}
