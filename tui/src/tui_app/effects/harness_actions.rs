use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{Harness, LocalEventStore};
use rust_i18n::t;

use super::actions::IdleActionContext;
use crate::strings::app;
use crate::tui_app::background::{
    PendingOpKind, ProbeRequest, SaveHarnessRequest, spawn_delete_harness, spawn_probe_harness,
    spawn_save_harness, spawn_sync_registry,
};
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{SwitchHarnessRequest, SwitchRequester, spawn_switch_harness};
use crate::tui_app::state::{ToastKind, TuiState};

pub(super) fn sync_registry(ctx: &mut IdleActionContext<'_>) {
    let (op_id, cancel) = ctx.state.start_pending_op(
        PendingOpKind::SyncingRegistry,
        t!(app::OP_SYNCING_REGISTRY).into_owned(),
    );
    spawn_sync_registry(op_id, ctx.store.clone(), cancel, ctx.bg_tx.clone());
}

pub(super) fn probe_harness(
    ctx: &mut IdleActionContext<'_>,
    label: String,
    harness_id: Option<String>,
    harness: Harness,
    in_form: bool,
) {
    let (op_id, cancel) = ctx.state.start_pending_op(
        PendingOpKind::ProbingHarness(label.clone()),
        t!(app::OP_PROBING, label = label).into_owned(),
    );
    spawn_probe_harness(
        ctx.store.clone(),
        ProbeRequest {
            op_id,
            label,
            harness_id,
            harness,
            local_cwd: ctx.local_cwd.to_path_buf(),
            in_form,
            model_id: None,
        },
        cancel,
        ctx.bg_tx.clone(),
    );
}

pub(super) fn save_harness(ctx: &mut IdleActionContext<'_>, request: SaveHarnessRequest) {
    if ctx.state.pending_op_saves_harness() {
        return;
    }
    let (kind, label) = if request.auto_detect {
        (
            PendingOpKind::TryingAndSavingHarness,
            t!(app::OP_DETECTING_SAVING, id = request.id),
        )
    } else {
        (
            PendingOpKind::SavingHarness,
            t!(app::OP_SAVING, id = request.id),
        )
    };
    let (op_id, cancel) = ctx.state.start_pending_op(kind, label);
    spawn_save_harness(op_id, ctx.store.clone(), request, cancel, ctx.bg_tx.clone());
}

pub(super) fn delete_harness(ctx: &mut IdleActionContext<'_>, id: String) {
    let (op_id, _) = ctx.state.start_pending_op(
        PendingOpKind::DeletingHarness,
        t!(app::OP_REMOVING, id = id).into_owned(),
    );
    spawn_delete_harness(op_id, ctx.store.clone(), id, ctx.bg_tx.clone());
}

pub(super) async fn select_default_harness(ctx: &mut IdleActionContext<'_>, id: String) {
    let Some(active) = ctx
        .active
        .as_ref()
        .filter(|_| ctx.state.session.harness_of_next_turn() != id)
    else {
        let default_model = keep_as_default(ctx.store, ctx.state, &id).await;
        if ctx.active.is_none() {
            ctx.state.session.harness = id;
            ctx.state.session.controls.current_model = default_model;
            if ctx.state.pending_op_kind() == Some(&PendingOpKind::ConnectingSession) {
                ctx.state.overlay.overlay = None;
                spawn_connect_current(ctx.store, ctx.local_cwd, ctx.state, ctx.sess_tx);
            }
        }
        return;
    };
    let (op_id, cancel) = ctx.state.start_pending_op(
        PendingOpKind::SwitchingHarness,
        t!(app::OP_SWITCHING, id = id).into_owned(),
    );
    spawn_switch_harness(
        ctx.store.clone(),
        SwitchHarnessRequest {
            op_id,
            live: active.live.clone(),
            local_cwd: ctx.local_cwd.to_path_buf(),
            target: id,
            requested_by: SwitchRequester::ConnectScreen,
        },
        cancel,
        ctx.sess_tx.clone(),
    );
}

pub(super) async fn keep_as_default(
    store: &LocalEventStore,
    state: &mut TuiState,
    id: &str,
) -> Option<String> {
    let saved = store.choose_lead_harness(id).await;
    let cached = state.session.cached_setup.as_mut();
    let harness_default = cached
        .as_ref()
        .and_then(|cached| cached.harnesses.iter().find(|(known, _)| known == id))
        .and_then(|(_, harness)| harness.default_model().map(str::to_owned));
    match saved {
        Ok(settings) => {
            let lead_model = settings.lead_model.clone();
            if let Some(cached) = cached {
                cached.settings = settings;
            }
            lead_model.or(harness_default)
        }
        Err(error) => {
            state.set_toast(
                t!(app::DEFAULT_HARNESS_SAVE_FAILED, id = id, error = error).into_owned(),
                ToastKind::Error,
            );
            harness_default
        }
    }
}

pub(super) fn cancel_login(attempt: &mut Option<HarnessLoginAttempt>) {
    if let Some(attempt) = attempt.take() {
        attempt.cancel();
    }
}

pub(super) async fn start_login(ctx: &mut IdleActionContext<'_>, harness_name: String) {
    let Ok(registry) = ctx.store.load_registry().await else {
        ctx.state
            .set_toast(t!(app::LOGIN_DB_UNAVAILABLE).into_owned(), ToastKind::Error);
        return;
    };
    let started = registry.harness(&harness_name).and_then(|harness| {
        harness
            .login()
            .map(|config| HarnessLoginAttempt::start(config, harness.env()))
            .transpose()
    });
    match started {
        Ok(Some(attempt)) => {
            let status = attempt.status().await;
            cancel_login(ctx.login_attempt);
            *ctx.login_attempt = Some(attempt);
            if let Some(Overlay::Connect(connect)) = ctx.state.overlay.overlay.as_mut() {
                connect.login = Some((harness_name, status));
            }
        }
        Ok(None) => ctx.state.set_toast(
            t!(app::NO_LOGIN_COMMAND_CONFIGURED, id = harness_name).into_owned(),
            ToastKind::Info,
        ),
        Err(error) => ctx.state.set_toast(
            t!(app::LOGIN_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}
