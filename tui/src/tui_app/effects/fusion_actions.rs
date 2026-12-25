use acpc_core::LocalSettings;
use rust_i18n::t;

use super::actions::IdleActionContext;
use crate::strings::app;
use crate::tui_app::background::{FusionApplyRequest, PendingOpKind, spawn_apply_fusion};
use crate::tui_app::input::FusionApply;
use crate::tui_app::session_ops::orchestration_from_apply;
use crate::tui_app::state::TuiState;

pub(super) fn apply_fusion(ctx: &mut IdleActionContext<'_>, apply: FusionApply) {
    let settings_to_save = settings_with_tiers(ctx.state, &apply);
    let orchestration = orchestration_from_apply(&apply);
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
            orchestration,
            settings_to_save: Some(settings_to_save),
            live,
            current_harness: ctx.state.session.harness.clone(),
            current_model: ctx.state.session.controls.current_model.clone(),
            local_cwd: ctx.local_cwd.to_path_buf(),
        },
        cancel,
        ctx.bg_tx.clone(),
    );
}

fn settings_with_tiers(state: &TuiState, apply: &FusionApply) -> LocalSettings {
    let mut settings = state
        .session
        .cached_setup
        .as_ref()
        .map_or_default(|snapshot| snapshot.settings.clone());
    settings.tier_mode = apply.tier_mode;
    settings.lead_harness = Some(apply.lead_harness.clone());
    settings.lead_model = apply.lead_model.clone();
    settings.middle_harness = apply.middle_harness.clone();
    settings.middle_model = apply.middle_model.clone();
    settings.worker_harness = apply.worker_harness.clone();
    settings.worker_model = apply.worker_model.clone();
    settings.delegation_policy = apply.delegation_policy;
    settings.delegation_timeout_secs = apply.delegation_timeout_secs;
    settings.allow_automated_workers = apply.allow_automated_workers;
    if !state.session.approval_mode.trim().is_empty() {
        settings.approval_mode = state.session.approval_mode.clone();
    }
    settings
}
