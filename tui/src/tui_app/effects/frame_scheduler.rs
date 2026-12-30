use std::time::{Duration, Instant as StdInstant};

use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;

const ANIMATION_INTERVAL: Duration = Duration::from_millis(100);

pub(crate) struct FrameScheduler {
    animation: Option<Interval>,
}

impl FrameScheduler {
    pub(crate) fn new() -> Self {
        Self { animation: None }
    }

    pub(crate) fn sync_animation(&mut self, state: &TuiState, has_login: bool) {
        if needs_animation(state, has_login) {
            if self.animation.is_none() {
                let mut ticker =
                    interval_at(Instant::now() + ANIMATION_INTERVAL, ANIMATION_INTERVAL);
                ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                self.animation = Some(ticker);
            }
        } else {
            self.animation = None;
        }
    }

    pub(crate) async fn next_wakeup(&mut self, state: &TuiState, has_login: bool) {
        self.sync_animation(state, has_login);
        let deadline = next_deadline(state);
        match (&mut self.animation, deadline) {
            (Some(ticker), Some(until)) => {
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = tokio::time::sleep_until(until) => {}
                }
            }
            (Some(ticker), None) => {
                ticker.tick().await;
            }
            (None, Some(until)) => {
                tokio::time::sleep_until(until).await;
            }
            (None, None) => {
                std::future::pending::<()>().await;
            }
        }
    }
}

pub(crate) fn needs_animation(state: &TuiState, has_login: bool) -> bool {
    let overlay_loading = match &state.overlay.overlay {
        Some(Overlay::Setup(setup)) => setup.connect.loading || setup.tiers.loading,
        Some(Overlay::ModelPicker(picker)) => picker.loading,
        Some(Overlay::Tree(view)) => view.is_loading,
        Some(Overlay::SideQuestion(view)) => view.is_running(),
        _ => false,
    };
    state.session.active_turn.is_some()
        || !state.session.queued_launch_prompts.is_empty()
        || state.notifications.pending_op.is_some()
        || state.session_is_starting()
        || state.session.mode_change.is_some()
        || overlay_loading
        || has_login
}

fn next_deadline(state: &TuiState) -> Option<Instant> {
    let now = StdInstant::now();
    let toast_until = state
        .notifications
        .toast
        .as_ref()
        .and_then(|toast| toast.expires_at)
        .filter(|at| *at > now);
    let earliest = toast_until?;
    let remaining = earliest.saturating_duration_since(now);
    Some(Instant::now() + remaining)
}
