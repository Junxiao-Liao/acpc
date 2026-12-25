use rust_i18n::t;

use super::actions::IdleActionContext;
use crate::strings::app;
use crate::tui_app::background::{FusionApplyRequest, PendingOpKind, spawn_apply_fusion};
use crate::tui_app::input::FusionApply;
use crate::tui_app::session_ops::orchestration_from_apply;

pub(super) fn apply_fusion(ctx: &mut IdleActionContext<'_>, apply: FusionApply) {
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
            live,
            current_harness: ctx.state.session.harness.clone(),
            current_model: ctx.state.session.controls.current_model.clone(),
            local_cwd: ctx.local_cwd.to_path_buf(),
        },
        cancel,
        ctx.bg_tx.clone(),
    );
}
