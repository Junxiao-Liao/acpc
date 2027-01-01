use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::harness_login::HarnessLoginAttempt;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use rust_i18n::t;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::bg_results_fusion::apply_fusion;
use super::harness_actions::{
    cancel_login, delete_harness, probe_harness, save_harness, select_default_harness, start_login,
    sync_registry,
};
use crate::remote_bridge::LiveBridge;
use crate::strings::app;
use crate::tui_app::background::{BgResult, PendingOpKind, SaveHarnessRequest, spawn_reload_setup};
use crate::tui_app::board_actions::post_to_board;
use crate::tui_app::bridge_actions::{
    EnableBridgeContext, clear_bridge, copy_bridge_link, disable_bridge, enable_bridge,
    open_bridge_overlay,
};
use crate::tui_app::conversation_actions::{
    cancel_turn, continue_from, copy_whole_conversation, delete_session, export_transcript,
    fork_session, open_sessions_overlay, resolve_permission, resume_session, start_new_session,
    submit_prompt,
};
use crate::tui_app::conversation_tree::open_tree;
use crate::tui_app::cpu_profile::take_cpu_profile;
use crate::tui_app::form_actions::resolve_form;
use crate::tui_app::history_actions::load_older_history;
use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, SetupOverlay, SetupTab};
use crate::tui_app::preference_actions::{apply_set_theme, cycle_mode, open_mode_picker, set_mode};
use crate::tui_app::session_ops::{
    ActiveSession, SessionBgResult, leave_session_started_for_commands, open_pending_form,
};
use crate::tui_app::side_question::ask_side_question;
use crate::tui_app::sign_in_actions::spawn_sign_in_request;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_actions::spawn_picker_probe;

pub(crate) struct IdleActionContext<'a> {
    pub active: &'a mut Option<ActiveSession>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a mut Option<(String, String)>,
    pub login_attempt: &'a mut Option<HarnessLoginAttempt>,
    pub bg_tx: &'a mpsc::UnboundedSender<BgResult>,
    pub sess_tx: &'a mpsc::UnboundedSender<SessionBgResult>,
    pub state: &'a mut TuiState,
    pub quitting: &'a CancellationToken,
}

pub(crate) async fn apply_idle_action(action: UiAction, mut ctx: IdleActionContext<'_>) {
    let effect: BoxFuture<'_, ()> = match action {
        UiAction::None | UiAction::OpenFormModelPicker => return,
        UiAction::Quit => return ctx.quitting.cancel(),
        UiAction::AskSideQuestion(question) => return ask_side_question(&mut ctx, question),
        UiAction::OpenTiers => return open_tiers_screen(&mut ctx).await,
        UiAction::OpenConnect => return open_connect_screen(&mut ctx).await,
        UiAction::OpenModePicker => return open_mode_picker(ctx.state),
        UiAction::OpenSessionsOverlay => return open_sessions_overlay(&mut ctx),
        UiAction::SyncRegistry => return sync_registry(&mut ctx),
        UiAction::CancelLogin => return cancel_login(ctx.login_attempt),
        UiAction::DeleteHarness(id) => return delete_harness(&mut ctx, id),
        UiAction::ApplyFusion(apply) => return apply_fusion(&mut ctx, apply),
        UiAction::ProbeHarness {
            label,
            harness_id,
            harness,
            in_form,
        } => return probe_harness(&mut ctx, label, harness_id, harness, in_form),
        UiAction::SaveHarness {
            original_id,
            id,
            harness,
            discovered_models,
            discovered_effort_model,
            discovered_effort_options,
            default_effort,
            auto_detect,
        } => {
            let request = SaveHarnessRequest {
                original_id,
                id,
                harness,
                local_cwd: ctx.local_cwd.to_path_buf(),
                discovered_models,
                discovered_effort_model,
                discovered_effort_options,
                default_effort,
                auto_detect,
                quitting: ctx.quitting.clone(),
            };
            return save_harness(&mut ctx, request);
        }
        UiAction::CancelTurn => cancel_turn(&mut ctx).boxed(),
        UiAction::SubmitPrompt(text) => submit_prompt(&mut ctx, text).boxed(),
        UiAction::ResolvePermission(id, decision) => {
            resolve_permission(&mut ctx, id, decision).boxed()
        }
        UiAction::ResolveForm(id, decision) => {
            resolve_form(ctx.active.as_ref(), ctx.state, id, decision).boxed()
        }
        UiAction::OpenFormOverlay => open_pending_form(ctx.active.as_ref(), ctx.state).boxed(),
        UiAction::ProbeActiveHarnessForPicker {
            harness_id,
            model_id,
        } => spawn_picker_probe(
            ctx.store,
            ctx.state,
            ctx.local_cwd,
            harness_id,
            model_id,
            ctx.bg_tx,
        )
        .boxed(),
        UiAction::SetMode(mode_id) => set_mode(&mut ctx, mode_id).boxed(),
        UiAction::CycleMode => cycle_mode(&mut ctx).boxed(),
        UiAction::SelectDefaultHarness(id) => select_default_harness(&mut ctx, id).boxed(),
        UiAction::SetTheme(theme) => apply_set_theme(ctx.store, ctx.state, theme).boxed(),
        UiAction::ResumeSession(id) => resume_session(&mut ctx, id).boxed(),
        UiAction::DeleteSession(id) => return delete_session(&mut ctx, id),
        UiAction::ForkSession => fork_session(&mut ctx).boxed(),
        UiAction::ContinueFrom { point, draft } => continue_from(&mut ctx, point, draft).boxed(),
        UiAction::OpenTreeOverlay => return open_tree(ctx.store, ctx.bg_tx, ctx.state),
        UiAction::ExportTranscript { path } => return export_transcript(&mut ctx, path),
        UiAction::TakeCpuProfile { seconds } => return take_cpu_profile(&mut ctx, seconds),
        UiAction::CopyConversation => return copy_whole_conversation(&mut ctx),
        UiAction::NewSession => start_new_session(&mut ctx).boxed(),
        UiAction::LoadOlderHistory => return load_older_history(&mut ctx),
        UiAction::StartLogin(harness_name) => start_login(&mut ctx, harness_name).boxed(),
        UiAction::OpenBridgeOverlay => {
            open_bridge_overlay(ctx.store, ctx.bridge_config.as_ref(), ctx.state).boxed()
        }
        UiAction::CopyBridgeLink => return copy_link_of_session(&mut ctx),
        UiAction::EnableBridge { origin, sign_in } => {
            enable_bridge(origin, sign_in, bridge_enabling_context(&mut ctx)).boxed()
        }
        UiAction::SignInToBridge(request) => {
            return spawn_sign_in_request(request, ctx.sess_tx.clone());
        }
        UiAction::DisableBridge => {
            disable_bridge(ctx.store, ctx.bridge_config, ctx.bridge, ctx.state).boxed()
        }
        UiAction::PostToBoard(board) => post_to_board(&mut ctx, board).boxed(),
        UiAction::ClearBridge => {
            clear_bridge(ctx.store, ctx.bridge_config, ctx.bridge, ctx.state).boxed()
        }
    };
    effect.await;
}

fn copy_link_of_session(ctx: &mut IdleActionContext<'_>) {
    copy_bridge_link(ctx.bridge_config.as_ref(), ctx.state);
}

fn bridge_enabling_context<'a>(ctx: &'a mut IdleActionContext<'_>) -> EnableBridgeContext<'a> {
    EnableBridgeContext {
        active: ctx.active,
        store: ctx.store,
        local_cwd: ctx.local_cwd,
        bridge: ctx.bridge,
        bridge_config: ctx.bridge_config,
        sess_tx: ctx.sess_tx,
        state: ctx.state,
    }
}

pub(crate) fn open_connect(
    store: &LocalEventStore,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
    first_run: bool,
) {
    open_setup(store, bg_tx, state, SetupTab::Harnesses, first_run);
}

pub(crate) fn open_setup(
    store: &LocalEventStore,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
    active_tab: SetupTab,
    first_run: bool,
) {
    let refused_tiers = state
        .overlay
        .closed_tiers
        .take_if(|screen| screen.refused_draft.is_some());
    let snapshot = state.session.cached_setup.clone().unwrap_or_default();
    let setup = SetupOverlay::from_snapshot(
        active_tab,
        snapshot,
        &state.session.harness,
        first_run,
        refused_tiers,
    );
    state.overlay.overlay = Some(Overlay::Setup(Box::new(setup)));
    let op_id = state.notifications.pending_op.is_none().then(|| {
        let (op_id, _) = state.start_pending_op(
            PendingOpKind::LoadingSetup,
            t!(app::OP_LOADING).into_owned(),
        );
        op_id
    });
    spawn_reload_setup(op_id, store.clone(), bg_tx.clone());
}

async fn open_tiers_screen(ctx: &mut IdleActionContext<'_>) {
    leave_session_started_for_commands(ctx).await;
    open_setup(ctx.store, ctx.bg_tx, ctx.state, SetupTab::Tiers, false);
}

async fn open_connect_screen(ctx: &mut IdleActionContext<'_>) {
    leave_session_started_for_commands(ctx).await;
    open_setup(ctx.store, ctx.bg_tx, ctx.state, SetupTab::Harnesses, false);
}
