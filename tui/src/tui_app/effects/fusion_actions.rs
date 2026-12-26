use rust_i18n::t;

use super::actions::IdleActionContext;
use crate::strings::app;
use crate::tui_app::background::{FusionApplyRequest, PendingOpKind, spawn_apply_fusion};
use crate::tui_app::input::FusionApply;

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
