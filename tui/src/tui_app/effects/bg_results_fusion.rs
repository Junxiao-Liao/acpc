use acpc_core::{TierCandidate, TierSetup};
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use super::actions::IdleActionContext;
use crate::strings::app;
use crate::tui_app::background::{
    FusionApplyRequest, FusionOutcome, PendingOpKind, SetupSnapshot, spawn_apply_fusion,
};
use crate::tui_app::input::FusionApply;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::tiers_state::mark_tiers_saved;

pub(super) fn apply_fusion(ctx: &mut IdleActionContext<'_>, apply: FusionApply) {
    let live = ctx
        .active
        .as_ref()
        .filter(|_| apply.apply_to_session)
        .map(|active| active.live.clone());
    let kind = if live.is_some() {
        PendingOpKind::ApplyingFusion
    } else {
        PendingOpKind::SavingTiers
    };
    let (op_id, cancel) = ctx
        .state
        .start_pending_op(kind, t!(app::OP_APPLYING_TIERS).into_owned());
    spawn_apply_fusion(
        ctx.store.clone(),
        FusionApplyRequest {
            op_id,
            apply,
            live,
            current_harness: ctx.state.session.harness_of_next_turn().to_owned(),
            current_model: ctx.state.session.model_of_next_turn().map(str::to_owned),
            local_cwd: ctx.local_cwd.to_path_buf(),
            quitting: ctx.quitting.clone(),
        },
        cancel,
        ctx.bg_tx.clone(),
    );
}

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
        applies_next_turn,
    } = *outcome;
    let orchestration = apply.setup.active_orchestration();
    if let Some(cached) = state.session.cached_setup.as_mut() {
        cached.settings = saved_settings;
        cache_tier_preferences(cached, &apply.setup);
    }
    if apply.apply_to_session || state.session_is_starting() {
        state.session.tiers_named_on_command_line = false;
    }
    state.session.model_named_on_command_line = None;
    state.session.orchestration = orchestration;
    let has_live = controls.is_some();
    if let Some(controls) = controls {
        state.session.controls = controls;
    }
    if let Some(target) = switched_to.clone() {
        state.session.harness = target;
    } else if !has_live
        && (apply.apply_to_session || !state.session.session_connected)
        && let Some(lead) = apply.setup.lead_harness.clone()
        && !lead.is_empty()
    {
        state.session.harness = lead;
        state
            .session
            .controls
            .current_model
            .clone_from(&apply.setup.lead_model);
    }
    mark_tiers_saved(state, &apply);
    match model_error {
        Some(error) => show_tiers_error(state, model_error_message(switched_to, &error)),
        None => {
            let message = applied_message(switched_to, applies_next_turn);
            state.set_toast(message, ToastKind::Success);
        }
    }
}

fn model_error_message(switched_to: Option<String>, error: &str) -> String {
    match switched_to {
        Some(target) => t!(app::SWITCHED_MODEL_FAILED, target = target, error = error),
        None => t!(app::TIER_MODEL_UPDATE_FAILED, error = error),
    }
    .into_owned()
}

fn applied_message(switched_to: Option<String>, applies_next_turn: bool) -> String {
    match switched_to {
        Some(target) => t!(app::SWITCHED_TO, target = target),
        None if applies_next_turn => t!(app::TIERS_UPDATED_NEXT_TURN),
        None => t!(app::TIERS_UPDATED),
    }
    .into_owned()
}

fn show_refused_tiers(state: &mut TuiState, message: String) {
    state.return_prompts_no_longer_held();
    if let Some(screen) = state.overlay.closed_tiers.as_mut() {
        screen.show_refusal(message.clone());
    }
    let nothing_else_is_open = match state.overlay.overlay.as_ref() {
        None => state.composer.editor.is_empty() && state.overlay.approvals.cards.is_empty(),
        Some(Overlay::Tiers(reopened)) => !reopened.dirty(),
        Some(_) => false,
    };
    match state.overlay.closed_tiers.take_if(|_| nothing_else_is_open) {
        Some(refused) => state.overlay.overlay = Some(Overlay::Tiers(refused)),
        None => show_tiers_error(state, message),
    }
}

fn show_tiers_error(state: &mut TuiState, message: String) {
    state.return_prompts_no_longer_held();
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
    entry.model_id.clone_from(&candidate.model_id);
    entry.effort.clone_from(&candidate.effort);
    if changed {
        entry.revision += 1;
    }
}
