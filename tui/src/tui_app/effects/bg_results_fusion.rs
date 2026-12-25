use acpc_core::{ActiveOrchestration, TierCandidate, TierMode, TierSetup};
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{FusionOutcome, SetupSnapshot};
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
            show_refused_tiers(
                state,
                t!(app::TIER_UPDATE_FAILED, error = error).into_owned(),
            );
            return;
        }
    };
    state.overlay.closed_tiers = None;
    let FusionOutcome {
        apply,
        saved_settings,
        switched_to,
        controls,
        model_error,
    } = *outcome;
    let orchestration = apply.setup.active_orchestration();
    if let Some(cached) = state.session.cached_setup.as_mut() {
        cached.settings = saved_settings;
        cache_tier_preferences(cached, &apply.setup);
    }
    let mode_of = |active: &Option<ActiveOrchestration>| {
        active
            .as_ref()
            .map_or(TierMode::Solo, ActiveOrchestration::tier_mode)
    };
    let mode_changed = mode_of(&state.session.orchestration) != mode_of(&orchestration);
    state.session.orchestration = orchestration;
    if mode_changed {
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
        && (apply.apply_to_session || !state.session.session_connected)
        && let Some(lead) = apply.setup.lead_harness.clone()
        && !lead.is_empty()
    {
        state.session.harness = lead;
        state.session.controls.current_model = apply.setup.lead_model.clone();
    }
    mark_tiers_saved(state, &apply);
    match model_error {
        Some(error) => show_tiers_error(state, model_error_message(switched_to, &error)),
        None => state.set_toast(applied_message(switched_to), ToastKind::Success),
    }
}

fn model_error_message(switched_to: Option<String>, error: &str) -> String {
    match switched_to {
        Some(target) => t!(app::SWITCHED_MODEL_FAILED, target = target, error = error),
        None => t!(app::TIER_MODEL_UPDATE_FAILED, error = error),
    }
    .into_owned()
}

fn applied_message(switched_to: Option<String>) -> String {
    match switched_to {
        Some(target) => t!(app::SWITCHED_TO, target = target).into_owned(),
        None => t!(app::TIERS_UPDATED).into_owned(),
    }
}

fn show_refused_tiers(state: &mut TuiState, message: String) {
    state.return_queued_prompts();
    if let Some(screen) = state.overlay.closed_tiers.as_mut() {
        screen.show_refusal(message.clone());
    }
    let nothing_else_is_open = match state.overlay.overlay.as_ref() {
        None => state.composer.editor.is_empty() && state.overlay.pending_permissions.is_empty(),
        Some(Overlay::Tiers(reopened)) => !reopened.dirty(),
        Some(_) => false,
    };
    match state.overlay.closed_tiers.take_if(|_| nothing_else_is_open) {
        Some(refused) => state.overlay.overlay = Some(Overlay::Tiers(refused)),
        None => show_tiers_error(state, message),
    }
}

fn show_tiers_error(state: &mut TuiState, message: String) {
    state.return_queued_prompts();
    if let Some(Overlay::Tiers(screen)) = state.overlay.overlay.as_mut() {
        screen.status = message;
        screen.status_is_error = true;
    } else {
        state.set_toast(message, ToastKind::Error);
    }
}

fn cache_tier_preferences(cached: &mut SetupSnapshot, setup: &TierSetup) {
    let lead = setup.lead_harness.as_ref().map(|harness| {
        TierCandidate::new(harness)
            .with_model(setup.lead_model.clone())
            .with_effort(setup.lead_effort.clone())
    });
    for (tier, candidates) in [
        (Tier::Lead, lead.as_slice()),
        (Tier::Middle, setup.middle_candidates.as_slice()),
        (Tier::Worker, setup.worker_candidates.as_slice()),
    ] {
        for candidate in candidates.iter().rev() {
            cache_tier_preference(cached, tier, candidate);
        }
    }
}

fn cache_tier_preference(snapshot: &mut SetupSnapshot, tier: Tier, candidate: &TierCandidate) {
    if candidate.harness_id.is_empty() {
        return;
    }
    let entry = snapshot
        .tier_preferences
        .entry((tier, candidate.harness_id.clone()))
        .or_default();
    let changed = entry.model_id != candidate.model_id || entry.effort != candidate.effort;
    entry.model_id = candidate.model_id.clone();
    entry.effort = candidate.effort.clone();
    if changed {
        entry.revision += 1;
    }
}
