mod file_index_refresh;
mod startup;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::harness_login::HarnessLoginAttempt;
use acpc_core::{EventSubscription, LocalEventStore};
use acpc_protocol::events::{Event, SessionEvent};
use crossterm::event::{Event as TermEvent, KeyCode, KeyEventKind};
use rust_i18n::t;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use self::file_index_refresh::maybe_scan_file_index;
use self::startup::{StartupOutcome, start_app};
use super::AppLaunch;
use super::render;
use super::runner_support::{
    BridgeActivity, auto_open_pending_form, drain_and_coalesce_events, driver_failure,
    next_bridge_activity, next_decision_event, next_history_batch, poll_login,
};
use crate::cli::terminal_output::write_stderr_line;
use crate::remote_bridge::{BridgeCommand, LiveBridge};
use crate::strings::app;
use crate::termination::termination_requested;
use crate::tui_app::actions::{IdleActionContext, apply_idle_action};
use crate::tui_app::background::{BgResult, PendingOpKind, spawn_reload_setup};
use crate::tui_app::bg_results::apply_bg_result;
use crate::tui_app::bridge::handle_idle_command;
use crate::tui_app::clipboard::hand_over_os_clipboard;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::file_completion::refresh_file_matches;
use crate::tui_app::frame_scheduler::FrameScheduler;
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::input_clipboard::handle_paste;
use crate::tui_app::pointer::{PointerState, handle_mouse};
use crate::tui_app::session_bg_results::{
    SessionBgContext, apply_session_bg_result, release_held_prompts,
};
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult};
use crate::tui_app::state::pending_approvals::PendingApprovals;
use crate::tui_app::state::state_events::turn_failure_message;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::terminal_events::{next_terminal_event, spawn_terminal_event_reader};
use crate::tui_app::terminal_guard::{
    AppTerminal, TerminalGuard, create_terminal, draw_synchronized,
};

const HISTORY_FRAME_INTERVAL: Duration = Duration::from_millis(33);
const SESSION_SHUTDOWN_LIMIT: Duration = Duration::from_millis(250);

pub(crate) async fn run_app(launch: AppLaunch) -> anyhow::Result<()> {
    let (bg_tx, bg_rx) = mpsc::unbounded_channel();
    let (sess_tx, sess_rx) = mpsc::unbounded_channel();
    let StartupOutcome {
        state,
        bridge_config,
    } = Box::pin(start_app(&launch, &bg_tx, &sess_tx)).await;
    let mut event_loop = AppEventLoop {
        storage_problem: launch.store.storage_problem(),
        store: launch.store,
        local_cwd: launch.local_cwd,
        state,
        active: None,
        bridge: None,
        bridge_config,
        login_attempt: None,
        bg_tx,
        bg_rx,
        sess_tx,
        sess_rx,
        event_subscription: None,
        decision_subscription: None,
        subscription_failed_for: None,
        scheduler: FrameScheduler::new(),
        pointer: PointerState::default(),
        metrics: RenderMetrics::default(),
        quitting: CancellationToken::new(),
        dirty: true,
        history_changed: false,
        last_drawn: Instant::now(),
        force_full_redraw: false,
    };

    let guard = TerminalGuard::enter()?;
    let mut terminal = create_terminal()?;
    let (event_tx, mut event_rx) = mpsc::channel(256);
    let input_cancel = CancellationToken::new();
    spawn_terminal_event_reader(event_tx, input_cancel.clone());
    let quitting = event_loop.quitting.clone();
    tokio::spawn(async move {
        termination_requested().await;
        quitting.cancel();
    });

    let result = Box::pin(event_loop.run(&mut terminal, &mut event_rx)).await;

    drop(guard);
    input_cancel.cancel();
    Box::pin(event_loop.shut_down()).await;
    hand_over_os_clipboard();
    result
}

struct AppEventLoop {
    store: LocalEventStore,
    local_cwd: PathBuf,
    state: TuiState,
    active: Option<ActiveSession>,
    bridge: Option<LiveBridge>,
    bridge_config: Option<(String, String)>,
    login_attempt: Option<HarnessLoginAttempt>,
    bg_tx: mpsc::UnboundedSender<BgResult>,
    bg_rx: mpsc::UnboundedReceiver<BgResult>,
    sess_tx: mpsc::UnboundedSender<SessionBgResult>,
    sess_rx: mpsc::UnboundedReceiver<SessionBgResult>,
    event_subscription: Option<(Uuid, EventSubscription)>,
    decision_subscription: Option<(Uuid, broadcast::Receiver<SessionEvent>)>,
    subscription_failed_for: Option<Uuid>,
    storage_problem: watch::Receiver<Option<String>>,
    scheduler: FrameScheduler,
    pointer: PointerState,
    metrics: RenderMetrics,
    quitting: CancellationToken,
    dirty: bool,
    history_changed: bool,
    last_drawn: Instant,
    force_full_redraw: bool,
}

impl AppEventLoop {
    async fn run(
        &mut self,
        terminal: &mut AppTerminal,
        terminal_events: &mut mpsc::Receiver<TermEvent>,
    ) -> anyhow::Result<()> {
        while !self.quitting.is_cancelled() {
            self.follow_active_session().await;
            if self.login_attempt.is_some()
                && poll_login(&mut self.login_attempt, &mut self.state).await
            {
                self.dirty = true;
            }
            self.detach_stopped_driver().await;
            self.release_held_prompts().await;
            self.start_again_with_chosen_harness();
            if self.state.prune_expired_toast() {
                self.dirty = true;
            }
            self.refresh_bridge_status();
            self.refresh_storage_problem();
            self.dirty |= auto_open_pending_form(self.active.as_ref(), &mut self.state).await;
            self.redraw_if_needed(terminal)?;
            Box::pin(self.handle_next_event(terminal_events)).await;
        }
        Ok(())
    }

    async fn follow_active_session(&mut self) {
        let active_id = self.active.as_ref().map(|live| live.logical_session_id);
        if self.subscription_failed_for != active_id {
            self.subscription_failed_for = None;
        }
        if self.event_subscription.as_ref().map(|(id, _)| *id) != active_id {
            self.event_subscription = None;
        }
        if self.decision_subscription.as_ref().map(|(id, _)| *id) != active_id {
            self.decision_subscription = None;
        }
        if self.decision_subscription.is_none()
            && let Some(live) = self.active.as_mut()
            && let Some(receiver) = live.decision_events.take()
        {
            self.decision_subscription = Some((live.logical_session_id, receiver));
        }
        if let Some(id) = active_id
            && self.event_subscription.is_none()
            && self.subscription_failed_for != Some(id)
        {
            match self.store.subscribe(id, self.state.session.last_seq).await {
                Ok(subscription) => self.event_subscription = Some((id, subscription)),
                Err(error) => {
                    self.subscription_failed_for = Some(id);
                    self.show_subscription_failure(&error);
                }
            }
            self.dirty = true;
        }
    }

    fn show_subscription_failure(&mut self, error: &anyhow::Error) {
        self.state
            .show_lasting_error(&t!(app::HISTORY_SUBSCRIPTION_FAILED, error = error));
    }

    async fn detach_stopped_driver(&mut self) {
        let Some(live) = self.active.as_ref() else {
            return;
        };
        let Some(error) = live.live.driver_error() else {
            return;
        };
        if let Some(old) = self.active.take() {
            let logical_session_id = old.logical_session_id;
            old.shutdown().await;
            self.apply_remaining_history(logical_session_id).await;
        }
        let state = &mut self.state;
        if let Some(old_bridge) = self.bridge.take() {
            old_bridge.cancel.cancel();
        }
        self.event_subscription = None;
        self.decision_subscription = None;
        if !state.last_row_says(&turn_failure_message(Some(&error))) {
            state.show_lasting_error(&t!(app::SESSION_STOPPED, error = error));
        }
        state.session.active_turn = None;
        state.session.turn_started_at = None;
        state.return_waiting_prompts();
        state.overlay.approvals = PendingApprovals::default();
        state.overlay.pending_forms.clear();
        state.session.session_connected = false;
        self.dirty = true;
    }

    async fn apply_remaining_history(&mut self, logical_session_id: Uuid) {
        while let Ok(events) = self
            .store
            .replay(logical_session_id, self.state.session.last_seq)
            .await
            && !events.is_empty()
        {
            self.apply_history_batch(Ok(events.into()));
        }
    }

    async fn release_held_prompts(&mut self) {
        let held = !self.state.session.queued_launch_prompts.is_empty();
        if held && !self.state.pending_op_holds_prompts() {
            release_held_prompts(self.active.as_ref(), &self.store, &mut self.state).await;
            self.dirty = true;
        }
    }

    fn start_again_with_chosen_harness(&mut self) {
        if self.active.is_none() && self.state.starting_harness_is_outdated() {
            spawn_connect_current(&self.store, &self.local_cwd, &mut self.state, &self.sess_tx);
            self.dirty = true;
        }
    }

    fn redraw_if_needed(&mut self, terminal: &mut AppTerminal) -> anyhow::Result<()> {
        if self.dirty || self.force_full_redraw {
            refresh_file_matches(&mut self.state.composer);
            draw_synchronized(terminal, self.force_full_redraw, |frame| {
                render::draw(frame, &self.state, &mut self.metrics);
            })?;
            self.dirty = false;
            self.history_changed = false;
            self.last_drawn = Instant::now();
            self.force_full_redraw = false;
        }
        Ok(())
    }

    fn refresh_bridge_status(&mut self) {
        let status = self
            .bridge
            .as_ref()
            .map(|live| live.status.borrow().clone());
        self.dirty |= self.state.show_bridge_status(status);
    }

    fn refresh_storage_problem(&mut self) {
        let problem = self.storage_problem.borrow_and_update().clone();
        self.dirty |= self.state.show_storage_problem(problem);
    }

    async fn handle_next_event(&mut self, terminal_events: &mut mpsc::Receiver<TermEvent>) {
        let next_history_frame = self.last_drawn + HISTORY_FRAME_INTERVAL;
        tokio::select! {
            () = self.quitting.cancelled() => {}
            _ = tokio::time::sleep_until(next_history_frame), if self.history_changed => {
                self.dirty = true;
            }
            _ = self.scheduler.next_wakeup(&self.state, self.login_attempt.is_some()) => {
                self.state.viewport.tick = self.state.viewport.tick.wrapping_add(1);
                self.dirty = true;
            }
            batch = next_history_batch(&mut self.event_subscription) => {
                self.apply_history_batch(batch);
            }
            decision_event = next_decision_event(&mut self.decision_subscription) => {
                self.apply_decision_event(&decision_event);
            }
            Ok(()) = self.storage_problem.changed() => {}
            _ = driver_failure(self.active.as_ref()) => {}
            Some(result) = self.bg_rx.recv() => {
                self.apply_background_results(result);
            }
            Some(result) = self.sess_rx.recv() => {
                self.apply_session_result(result).await;
            }
            first = next_terminal_event(terminal_events) => {
                self.apply_terminal_events(first, terminal_events).await;
            }
            activity = next_bridge_activity(&mut self.bridge) => {
                if let BridgeActivity::Command(command) = activity {
                    self.apply_bridge_command(command).await;
                }
            }
        }
    }

    fn apply_history_batch(&mut self, batch: anyhow::Result<Arc<[SessionEvent]>>) {
        match batch {
            Ok(batch) => {
                for event in batch.iter() {
                    self.state.session.session_history.remember_live(event);
                    self.state.apply_event(event);
                }
                if batch
                    .iter()
                    .any(|event| matches!(event.event, Event::PromptSubmitted { .. }))
                {
                    spawn_reload_setup(None, self.store.clone(), self.bg_tx.clone());
                }
                self.history_changed = true;
            }
            Err(error) => {
                if let Some((id, _)) = self.event_subscription.take() {
                    self.subscription_failed_for = Some(id);
                }
                self.show_subscription_failure(&error);
                self.dirty = true;
            }
        }
    }

    fn apply_decision_event(&mut self, decision_event: &Result<SessionEvent, RecvError>) {
        if matches!(decision_event, Err(RecvError::Closed)) {
            self.decision_subscription = None;
        }
        self.dirty = true;
    }

    fn apply_background_results(&mut self, first: BgResult) {
        apply_bg_result(first, &mut self.state);
        while let Ok(more) = self.bg_rx.try_recv() {
            apply_bg_result(more, &mut self.state);
        }
        self.dirty = true;
    }

    async fn apply_session_result(&mut self, result: SessionBgResult) {
        Box::pin(apply_session_bg_result(
            result,
            SessionBgContext {
                active: &mut self.active,
                bridge: &mut self.bridge,
                bridge_config: &mut self.bridge_config,
                store: &self.store,
                local_cwd: &self.local_cwd,
                bg_tx: &self.bg_tx,
                sess_tx: &self.sess_tx,
                state: &mut self.state,
            },
        ))
        .await;
        self.dirty = true;
    }

    async fn apply_terminal_events(
        &mut self,
        first: TermEvent,
        terminal_events: &mut mpsc::Receiver<TermEvent>,
    ) {
        for event in drain_and_coalesce_events(first, terminal_events) {
            let (action, changed) = self.interpret_terminal_event(event);
            maybe_scan_file_index(&mut self.state, &self.local_cwd, &self.bg_tx);
            if matches!(action, UiAction::None) {
                self.dirty |= changed;
                continue;
            }
            self.apply_action(action).await;
            if self.quitting.is_cancelled() {
                break;
            }
        }
    }

    fn interpret_terminal_event(&mut self, event: TermEvent) -> (UiAction, bool) {
        match event {
            TermEvent::Resize(_, _) | TermEvent::FocusGained => {
                self.force_full_redraw = true;
                (UiAction::None, true)
            }
            TermEvent::Paste(text) => {
                self.state.close_refusal();
                handle_paste(&mut self.state, &text);
                (UiAction::None, true)
            }
            TermEvent::Mouse(mouse) => {
                handle_mouse(&mut self.state, mouse, &self.metrics, &mut self.pointer)
            }
            TermEvent::Key(key) if key.kind != KeyEventKind::Release => {
                self.state.close_refusal();
                if key.code != KeyCode::Enter {
                    self.state.session.asked_to_leave_for = None;
                }
                (handle_key(&mut self.state, key, &self.metrics), true)
            }
            _ => (UiAction::None, false),
        }
    }

    async fn apply_action(&mut self, action: UiAction) {
        apply_idle_action(
            action,
            IdleActionContext {
                active: &mut self.active,
                store: &self.store,
                local_cwd: &self.local_cwd,
                bridge: &mut self.bridge,
                bridge_config: &mut self.bridge_config,
                login_attempt: &mut self.login_attempt,
                bg_tx: &self.bg_tx,
                sess_tx: &self.sess_tx,
                state: &mut self.state,
                metrics: &self.metrics,
                quitting: &self.quitting,
            },
        )
        .await;
        self.dirty = true;
    }

    async fn apply_bridge_command(&mut self, command: BridgeCommand) {
        if let Some(live) = self.active.as_mut() {
            Box::pin(handle_idle_command(
                command,
                live,
                &self.store,
                &self.local_cwd,
                &mut self.state,
                &self.sess_tx,
            ))
            .await;
            self.dirty = true;
        }
    }

    fn is_saving_settings(&self) -> bool {
        self.state
            .pending_op_kind()
            .is_some_and(PendingOpKind::saves_settings)
    }

    async fn finish_saving_settings(&mut self) {
        while self.is_saving_settings() {
            let Some(result) = self.bg_rx.recv().await else {
                return;
            };
            if let Some(error) = result.save_error() {
                write_stderr_line(t!(app::SAVE_FAILED, error = error));
            }
            apply_bg_result(result, &mut self.state);
        }
    }

    async fn shut_down(mut self) {
        if self.is_saving_settings() {
            write_stderr_line(t!(app::SAVING_BEFORE_EXIT));
        }
        self.quitting.cancel();
        self.finish_saving_settings().await;
        let notifications = self.state.notifications;
        let pending_op = notifications
            .pending_op
            .filter(|op| !op.kind.saves_settings());
        for op in pending_op.into_iter().chain(notifications.launch) {
            op.cancel.cancel();
        }
        if let Some(attempt) = self.login_attempt {
            attempt.cancel();
        }
        if let Some(bridge) = self.bridge {
            bridge.close().await;
        }
        if let Some(live) = self.active {
            let _ = tokio::time::timeout(SESSION_SHUTDOWN_LIMIT, live.shutdown()).await;
        }
    }
}
