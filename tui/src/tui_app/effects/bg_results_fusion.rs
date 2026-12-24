use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{FusionOutcome, SetupSnapshot};
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::tiers_state::mark_tiers_saved;

pub(super) fn apply_fusion_applied(
    state: &mut TuiState,
    outcome: Result<Box<FusionOutcome>, String>,
) {
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            show_tiers_error(
                state,
                t!(app::TIER_UPDATE_FAILED, error = error).into_owned(),
            );
            return;
        }
    };
    let FusionOutcome {
        apply,
        orchestration,
        saved_settings,
        switched_to,
        controls,
        model_error,
    } = *outcome;
    if let Some(cached) = state.session.cached_setup.as_mut() {
        if let Some(settings) = saved_settings {
            cached.settings = settings;
        }
        cache_tier_preferences(cached, &apply);
    }
    let orchestration_changed = state.session.orchestration != orchestration;
    state.session.orchestration = orchestration;
    if orchestration_changed {
        state.clear_worker_tree();
    }
    let has_live = controls.is_some();
    if let Some(controls) = controls {
        state.session.controls = controls;
    }
    if let Some(target) = switched_to.clone() {
        state.session.harness = target;
        state.clear_worker_tree();
    } else if !has_live
        && !apply.lead_harness.is_empty()
        && (apply.apply_to_session || !state.session.session_connected)
    {
        state.session.harness = apply.lead_harness.clone();
        state.session.controls.current_model = apply.lead_model.clone();
    }
    mark_tiers_saved(state, &apply);
    match model_error {
        Some(error) => show_tiers_error(state, model_error_message(switched_to, &error)),
        None => close_applied_tiers(state, switched_to),
    }
}

fn model_error_message(switched_to: Option<String>, error: &str) -> String {
    match switched_to {
        Some(target) => t!(app::SWITCHED_MODEL_FAILED, target = target, error = error),
        None => t!(app::TIER_MODEL_UPDATE_FAILED, error = error),
    }
    .into_owned()
}

fn close_applied_tiers(state: &mut TuiState, switched_to: Option<String>) {
    let message = match switched_to {
        Some(target) => t!(app::SWITCHED_TO, target = target).into_owned(),
        None => t!(app::TIERS_UPDATED).into_owned(),
    };
    if matches!(state.overlay.overlay.as_ref(), Some(Overlay::Tiers(_))) {
        state.overlay.overlay = None;
    }
    state.set_toast(message, ToastKind::Success);
}

fn show_tiers_error(state: &mut TuiState, message: String) {
    if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        screen.status = message;
        screen.status_is_error = true;
    } else {
        state.set_toast(message, ToastKind::Error);
    }
}

fn cache_tier_preferences(cached: &mut SetupSnapshot, apply: &FusionApply) {
    let tiers = [
        (
            Tier::Lead,
            Some(&apply.lead_harness),
            &apply.lead_model,
            &apply.lead_effort,
        ),
        (
            Tier::Middle,
            apply.middle_harness.as_ref(),
            &apply.middle_model,
            &apply.middle_effort,
        ),
        (
            Tier::Worker,
            apply.worker_harness.as_ref(),
            &apply.worker_model,
            &apply.worker_effort,
        ),
    ];
    for (tier, harness, model, effort) in tiers {
        if let Some(harness) = harness {
            cache_tier_preference(cached, tier, harness, model.clone(), effort.clone());
        }
    }
}

fn cache_tier_preference(
    snapshot: &mut SetupSnapshot,
    tier: Tier,
    harness: &str,
    model: Option<String>,
    effort: Option<String>,
) {
    if harness.is_empty() {
        return;
    }
    let effort = effort.filter(|value| !value.trim().is_empty());
    let entry = snapshot
        .tier_preferences
        .entry((tier, harness.to_owned()))
        .or_default();
    let changed = entry.model_id != model || entry.effort != effort;
    entry.model_id = model;
    entry.effort = effort;
    if changed {
        entry.revision += 1;
    }
}
