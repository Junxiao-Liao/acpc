use std::time::{Duration, Instant as StdInstant};

use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;

const ANIMATION_INTERVAL: Duration = Duration::from_millis(100);
pub const APPROVAL_GRACE_MS: u64 = 300;

pub struct FrameScheduler {
    animation: Option<Interval>,
}

impl FrameScheduler {
    pub fn new() -> Self {
        Self { animation: None }
    }

    pub fn sync_animation(&mut self, state: &TuiState, has_login: bool) {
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

    pub async fn next_wakeup(&mut self, state: &TuiState, has_login: bool) {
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

pub fn needs_animation(state: &TuiState, has_login: bool) -> bool {
    let overlay_loading = match &state.overlay {
        Some(Overlay::Setup(setup)) => setup.loading,
        Some(Overlay::ModelPicker(picker)) => picker.loading,
        _ => false,
    };
    state.active_turn.is_some() || state.pending_op.is_some() || overlay_loading || has_login
}

fn next_deadline(state: &TuiState) -> Option<Instant> {
    let now = StdInstant::now();
    let toast_until = state
        .toast
        .as_ref()
        .map(|toast| toast.expires_at)
        .filter(|at| *at > now);
    let grace_until = state
        .approval_shown_at
        .map(|shown| shown + Duration::from_millis(APPROVAL_GRACE_MS))
        .filter(|at| *at > now);
    let workers_until = if state.workers_auto && !state.workers_focused && state.show_workers_pane {
        state
            .workers_idle_since
            .map(|since| since + Duration::from_secs(8))
            .filter(|at| *at > now)
    } else {
        None
    };
    let earliest = [toast_until, grace_until, workers_until]
        .into_iter()
        .flatten()
        .min()?;
    let remaining = earliest.saturating_duration_since(now);
    Some(Instant::now() + remaining)
}
