use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{Harness, LocalEventStore};
use acpc_protocol::orchestration::Tier;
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

pub(super) fn select_default_harness(ctx: &mut IdleActionContext<'_>, id: String) {
    let Some(active) = ctx
        .active
        .as_ref()
        .filter(|_| ctx.state.session.harness != id)
    else {
        let default_model = keep_as_default(ctx.store, ctx.state, &id);
        if ctx.active.is_none() {
            ctx.state.session.harness = id;
            ctx.state.session.controls.current_model = default_model;
            if ctx.state.pending_op_kind() == Some(&PendingOpKind::ConnectingSession) {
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

pub(super) fn keep_as_default(
    store: &LocalEventStore,
    state: &mut TuiState,
    id: &str,
) -> Option<String> {
    spawn_save_lead_harness(store.clone(), id.to_owned());
    cache_lead_harness(state, id)
}

fn cache_lead_harness(state: &mut TuiState, id: &str) -> Option<String> {
    let cached = state.session.cached_setup.as_mut()?;
    let remembered_model = cached
        .tier_preferences
        .get(&(Tier::Lead, id.to_owned()))
        .and_then(|preference| preference.model_id.clone());
    cached.settings.lead_harness = Some(id.to_owned());
    cached.settings.lead_model = remembered_model.clone();
    remembered_model.or_else(|| {
        cached
            .harnesses
            .iter()
            .find(|(known, _)| known == id)
            .and_then(|(_, harness)| harness.default_model().map(str::to_owned))
    })
}

fn spawn_save_lead_harness(store: LocalEventStore, id: String) {
    tokio::spawn(async move {
        if let Ok(preference) = store.get_tier_preferences(Tier::Lead, &id).await {
            let _ = store
                .update_settings(|settings| {
                    settings.lead_harness = Some(id);
                    settings.lead_model = preference.model_id;
                    Ok(())
                })
                .await;
        }
    });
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
