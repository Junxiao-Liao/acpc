mod bridge;
mod commands;
mod editor;
mod form_state;
mod fusion_overlay;
mod harness_actions;
mod harnesses_overlay;
mod input;
mod input_overlays;
mod markdown;
mod overlay_state;
mod render;
mod render_overlays;
mod session_ops;
mod state;
mod theme;
mod turn_runner;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{ActiveOrchestration, LocalEventStore};
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event as TermEvent};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::bridge::{handle_idle_command, open_bridge, recv_bridge};
use crate::tui_app::harness_actions::{
    handle_delete_harness, handle_probe_harness, handle_save_harness,
    handle_select_default_harness, handle_sync_registry,
};
use crate::tui_app::input::{UiAction, handle_key, handle_paste};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ActiveSession, apply_fusion_settings, build_fusion_overlay, build_harnesses_overlay,
    open_pending_form, perform_switch, refresh_events, resume_existing_session, start_new_session,
};
use crate::tui_app::state::TuiState;
use crate::tui_app::turn_runner::{TurnRunContext, run_turn};

pub struct AppLaunch {
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub harness_override: Option<String>,
    pub model_override: Option<String>,
    pub import_native: Option<String>,
    pub resume_id: Option<Uuid>,
    pub open_resume_picker: bool,
    pub orchestration_override: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste, LeaveAlternateScreen);
        let _ = disable_raw_mode();
    }
}

pub fn should_use_fullscreen(plain: bool) -> bool {
    !plain && io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub async fn run_app(launch: AppLaunch) -> anyhow::Result<()> {
    let AppLaunch {
        store,
        local_cwd,
        harness_override,
        model_override,
        import_native,
        resume_id,
        open_resume_picker,
        orchestration_override,
        bridge_host,
        bridge_token,
    } = launch;

    let mut state = TuiState::new(local_cwd.clone());
    let settings = store.load_settings().await?;
    let initial_orch = orchestration_override.or_else(|| {
        settings
            .allow_automated_workers
            .then(|| settings.active_orchestration())
            .flatten()
    });
    if let Some(orch) = initial_orch {
        state.show_workers_pane = true;
        state.orchestration = Some(orch);
    }

    let harnesses = store.list_harnesses().await?;
    let mut active: Option<ActiveSession> = None;

    if harnesses.is_empty() {
        let ov = build_harnesses_overlay(&store, true, String::new(), false).await;
        state.overlay = Some(Overlay::Harnesses(ov));
    } else if open_resume_picker {
        let sessions = store.recent_sessions().await.unwrap_or_default();
        state.overlay = Some(Overlay::Sessions {
            sessions,
            selected: 0,
        });
    } else if let Some(id) = resume_id {
        match resume_existing_session(
            &store,
            &local_cwd,
            id,
            model_override.as_deref(),
            &mut state,
        )
        .await
        {
            Ok(session) => active = Some(session),
            Err(error) => {
                state.notice = format!("Could not resume session: {error}");
            }
        }
    } else {
        match start_new_session(
            &store,
            &local_cwd,
            harness_override.as_deref(),
            model_override.as_deref(),
            import_native.as_deref(),
            &mut state,
        )
        .await
        {
            Ok(session) => active = Some(session),
            Err(error) => {
                state.notice = format!("Could not launch harness: {error}");
                let ov =
                    build_harnesses_overlay(&store, false, format!("Launch failed: {error}"), true)
                        .await;
                state.overlay = Some(Overlay::Harnesses(ov));
            }
        }
    }

    let mut bridge: Option<LiveBridge> = None;
    if let (Some(live), Some(host), Some(token)) = (active.as_ref(), bridge_host, bridge_token)
        && let Ok(opened) = open_bridge(live, &store, &local_cwd, &state.harness, host, token).await
    {
        state.bridge_active = true;
        bridge = Some(opened);
    }

    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (event_tx, mut event_rx) = mpsc::channel(128);
    let reader_stop = tokio_util::sync::CancellationToken::new();
    let stop_clone = reader_stop.clone();
    std::thread::Builder::new()
        .name("acpc-tui-input".into())
        .spawn(move || {
            while !stop_clone.is_cancelled() {
                if event::poll(Duration::from_millis(40)).unwrap_or(false)
                    && let Ok(ev) = event::read()
                    && matches!(
                        ev,
                        TermEvent::Key(_) | TermEvent::Paste(_) | TermEvent::Resize(_, _)
                    )
                    && event_tx.blocking_send(ev).is_err()
                {
                    break;
                }
            }
        })?;

    let mut store_watch = store.watch();
    let mut login_attempt: Option<HarnessLoginAttempt> = None;
    let mut deferred_switch: Option<String> = None;
    let mut quitting = false;
    let mut dirty = true;

    let result = loop {
        if let Some(live) = active.as_ref() {
            refresh_events(&store, live.logical_session_id, &mut state).await;
        }
        if poll_login(&mut login_attempt, &mut state).await {
            dirty = true;
        }
        if dirty {
            if let Err(error) = terminal.draw(|frame| render::draw(frame, &state)) {
                break Err(error.into());
            }
            dirty = false;
        }
        if quitting {
            break Ok(());
        }
        if let (Some(live), Some(target)) = (active.as_mut(), deferred_switch.take()) {
            perform_switch(live, &store, &local_cwd, &target, &mut state).await;
            dirty = true;
            continue;
        }
        if let Some(live) = active.as_mut()
            && let Some(turn) = live.queue.begin_next().await?
        {
            state.active_turn = Some(turn.id);
            state.turn_started_at = Some(Instant::now());
            let _ = terminal.draw(|frame| render::draw(frame, &state));
            let outcome = run_turn(
                &turn,
                TurnRunContext {
                    terminal: &mut terminal,
                    active: live,
                    store: &store,
                    store_watch: &mut store_watch,
                    local_cwd: &local_cwd,
                    event_rx: &mut event_rx,
                    bridge: &mut bridge,
                    state: &mut state,
                    quitting: &mut quitting,
                    deferred_switch: &mut deferred_switch,
                },
            )
            .await;
            state.controls = live.session.controls().clone();
            if let Err(error) = outcome {
                let _ = live.queue.discard_waiting().await;
                state.push_system(format!("Turn error: {error}"));
            }
            dirty = true;
            continue;
        }

        tokio::select! {
            changed = store_watch.changed() => {
                if changed.is_ok() {
                    dirty = true;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(250)), if login_attempt.is_some() => {
                dirty = true;
            }
            Some(ev) = event_rx.recv() => {
                match ev {
                    TermEvent::Resize(_, _) => {
                        dirty = true;
                    }
                    TermEvent::Paste(text) => {
                        handle_paste(&mut state, &text);
                        dirty = true;
                    }
                    TermEvent::Key(key) => {
                        let action = handle_key(&mut state, key);
                        apply_idle_action(
                            action,
                            &mut active,
                            &store,
                            &local_cwd,
                            &mut bridge,
                            &mut login_attempt,
                            &mut state,
                            &mut quitting,
                        )
                        .await;
                        dirty = true;
                    }
                    _ => {}
                }
            }
            Some(cmd) = recv_bridge(&mut bridge) => {
                if let Some(live) = active.as_mut() {
                    handle_idle_command(cmd, live, &store, &local_cwd, &mut state).await;
                    dirty = true;
                }
            }
        }
    };

    reader_stop.cancel();
    if let Some(attempt) = login_attempt {
        attempt.cancel();
    }
    if let Some(bridge) = bridge {
        bridge.cancel.cancel();
    }
    if let Some(live) = active {
        live.shutdown().await;
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn apply_idle_action(
    action: UiAction,
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    local_cwd: &std::path::Path,
    bridge: &mut Option<LiveBridge>,
    login_attempt: &mut Option<HarnessLoginAttempt>,
    state: &mut TuiState,
    quitting: &mut bool,
) {
    match action {
        UiAction::None | UiAction::CancelTurn => {}
        UiAction::Quit => *quitting = true,
        UiAction::SubmitPrompt(text) => {
            if let Some(live) = active.as_ref() {
                if let Err(error) = live.queue.submit(text).await {
                    state.notice = format!("Prompt error: {error}");
                }
            } else {
                state.notice = "Configure a harness first with /harnesses.".to_owned();
                let ov = build_harnesses_overlay(store, true, String::new(), false).await;
                state.overlay = Some(Overlay::Harnesses(ov));
            }
        }
        UiAction::ResolvePermission(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.broker.resolve(id, decision).await;
            }
        }
        UiAction::ResolveForm(id, decision) => {
            if let Some(live) = active.as_ref() {
                let _ = live.broker.resolve_form(id, decision).await;
            }
        }
        UiAction::OpenFormOverlay => {
            open_pending_form(active.as_ref(), state).await;
        }
        UiAction::OpenHarnessesOverlay => {
            let ov = build_harnesses_overlay(store, active.is_none(), String::new(), false).await;
            state.overlay = Some(Overlay::Harnesses(ov));
        }
        UiAction::SyncRegistry => {
            handle_sync_registry(active, store, state).await;
        }
        UiAction::ProbeHarness {
            label,
            harness,
            in_form,
        } => {
            handle_probe_harness(label, harness, in_form, local_cwd, state).await;
        }
        UiAction::SaveHarness {
            original_id,
            id,
            harness,
        } => {
            handle_save_harness(original_id, id, harness, active, store, local_cwd, state).await;
        }
        UiAction::DeleteHarness(id) => {
            handle_delete_harness(id, active, store, state).await;
        }
        UiAction::SelectDefaultHarness(id) => {
            handle_select_default_harness(id, active, store, local_cwd, state).await;
        }
        UiAction::OpenFusionOverlay => {
            let ov = build_fusion_overlay(store, state).await;
            state.overlay = Some(Overlay::Fusion(ov));
        }
        UiAction::ApplyFusion(apply) => {
            apply_fusion_settings(active, store, local_cwd, apply, state).await;
        }
        UiAction::SaveFusionProfile(profile) => {
            let name = profile.name.clone();
            match store.save_profile(&profile).await {
                Ok(()) => {
                    let ov = build_fusion_overlay(store, state).await;
                    state.overlay = Some(Overlay::Fusion(ov));
                    state.notice = format!("Saved Fusion profile '{name}'.");
                }
                Err(error) => {
                    if let Some(Overlay::Fusion(ref mut ov)) = state.overlay {
                        ov.error = format!("Profile save failed: {error}");
                    }
                }
            }
        }
        UiAction::DeleteFusionProfile(name) => {
            let _ = store.delete_profile(&name).await;
            let ov = build_fusion_overlay(store, state).await;
            state.overlay = Some(Overlay::Fusion(ov));
            state.notice = format!("Removed profile '{name}'.");
        }
        UiAction::OpenSwitchOverlay => {
            let harnesses = store
                .list_harnesses()
                .await
                .map(|map| map.into_keys().collect())
                .unwrap_or_default();
            state.overlay = Some(Overlay::SwitchHarness {
                harnesses,
                selected: 0,
            });
        }
        UiAction::SwitchHarness(target) => {
            if let Some(live) = active.as_mut() {
                perform_switch(live, store, local_cwd, &target, state).await;
            }
        }
        UiAction::SelectModel(model_id) => {
            if let Some(live) = active.as_mut() {
                match live.session.set_model(&model_id).await {
                    Ok(()) => {
                        state.controls = live.session.controls().clone();
                        state.notice = format!("Model set to {model_id}.");
                    }
                    Err(error) => {
                        state.notice = format!("Model update failed: {error}");
                    }
                }
            }
        }
        UiAction::OpenSessionsOverlay => {
            let sessions = store.recent_sessions().await.unwrap_or_default();
            state.overlay = Some(Overlay::Sessions {
                sessions,
                selected: 0,
            });
        }
        UiAction::ResumeSession(id) => {
            if let Some(old) = active.take() {
                old.shutdown().await;
            }
            if let Some(old_bridge) = bridge.take() {
                old_bridge.cancel.cancel();
                state.bridge_active = false;
            }
            match resume_existing_session(store, local_cwd, id, None, state).await {
                Ok(resumed) => {
                    *active = Some(resumed);
                    state.notice = format!("Resumed session #{}.", &id.to_string()[..8]);
                }
                Err(error) => {
                    state.notice = format!("Resume failed: {error}");
                }
            }
        }
        UiAction::NewSession => {
            if let Some(old) = active.take() {
                old.shutdown().await;
            }
            if let Some(old_bridge) = bridge.take() {
                old_bridge.cancel.cancel();
                state.bridge_active = false;
            }
            match start_new_session(store, local_cwd, None, None, None, state).await {
                Ok(started) => {
                    *active = Some(started);
                    state.notice = "Started a new session.".to_owned();
                }
                Err(error) => {
                    state.notice = format!("Could not start session: {error}");
                }
            }
        }
        UiAction::StartLogin => {
            let Ok(registry) = store.load_registry().await else {
                state.notice = "Login failed: database unavailable.".to_owned();
                return;
            };
            let harness_name = state.harness.clone();
            match registry.harness(&harness_name) {
                Ok(harness) => match harness.login() {
                    Some(config) => match HarnessLoginAttempt::start(config, harness.env()) {
                        Ok(attempt) => {
                            let status = attempt.status().await;
                            *login_attempt = Some(attempt);
                            state.overlay = Some(Overlay::Login {
                                harness: harness_name,
                                status,
                            });
                        }
                        Err(error) => state.notice = format!("Login failed: {error}"),
                    },
                    None => {
                        state.notice =
                            "Current harness has no configured login command.".to_owned();
                    }
                },
                Err(error) => state.notice = format!("Login failed: {error}"),
            }
        }
        UiAction::ConnectBridge { origin, token } => {
            if let Some(live) = active.as_ref() {
                if let Some(old) = bridge.take() {
                    old.cancel.cancel();
                }
                match open_bridge(live, store, local_cwd, &state.harness, origin, token).await {
                    Ok(opened) => {
                        *bridge = Some(opened);
                        state.bridge_active = true;
                        state.notice = "Remote-control bridge connected.".to_owned();
                    }
                    Err(error) => {
                        state.bridge_active = false;
                        state.notice = format!("Bridge failed: {error}");
                    }
                }
            }
        }
        UiAction::DisconnectBridge => {
            if let Some(old) = bridge.take() {
                old.cancel.cancel();
            }
            state.bridge_active = false;
            state.notice = "Remote-control bridge disconnected.".to_owned();
        }
    }
}

async fn poll_login(attempt: &mut Option<HarnessLoginAttempt>, state: &mut TuiState) -> bool {
    let Some(active) = attempt.as_ref() else {
        return false;
    };
    let status = active.status().await;
    if let Some(Overlay::Login {
        status: ref mut shown,
        ..
    }) = state.overlay
        && *shown != status
    {
        *shown = status;
        return true;
    }
    false
}
