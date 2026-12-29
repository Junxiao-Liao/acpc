use std::time::Duration;

use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::events::SessionEvent;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::history_actions::leave_session;
use crate::tui_app::history_view::clear_to_disconnected_draft;
use crate::tui_app::state::TuiState;

pub(crate) const STOPPING_IS_AWAITED_FOR: Duration = Duration::from_secs(1);
const LEAVING_IS_AWAITED_FOR: Duration = Duration::from_secs(2);

pub(crate) struct ActiveSession {
    pub live: LiveSession,
    pub logical_session_id: Uuid,
    pub decision_events: Option<broadcast::Receiver<SessionEvent>>,
    pub is_kept_without_prompts: bool,
}

impl ActiveSession {
    pub(crate) async fn leave(self, store: &LocalEventStore, stopping_is_awaited_for: Duration) {
        let id = self.logical_session_id;
        let may_forget = !self.is_kept_without_prompts;
        let stopping = tokio::spawn(async move { self.live.stop().await });
        let _ = timeout(stopping_is_awaited_for, stopping).await;
        if may_forget && has_no_prompt(store, id).await {
            let _ = store.delete_session(id).await;
        }
    }
}

pub(crate) fn stop_in_background(
    state: &mut TuiState,
    stopping: impl Future<Output = ()> + Send + 'static,
) {
    let earlier = state.session.stopping_session.take();
    state.session.stopping_session = Some(tokio::spawn(async move {
        tokio::join!(wait_until_stopped(earlier), stopping);
    }));
}

pub(crate) async fn wait_until_stopped(stopping: Option<JoinHandle<()>>) {
    if let Some(stopping) = stopping {
        let _ = timeout(LEAVING_IS_AWAITED_FOR, stopping).await;
    }
}

async fn has_no_prompt(store: &LocalEventStore, id: Uuid) -> bool {
    matches!(store.latest_turn_start(id).await, Ok(None))
}

pub(crate) async fn leave_session_started_for_commands(ctx: &mut IdleActionContext<'_>) {
    let was_for_commands = std::mem::take(&mut ctx.state.session.started_for_commands);
    let is_wanted =
        ctx.bridge_config.is_some() || !ctx.state.session.queued_launch_prompts.is_empty();
    if !was_for_commands || is_wanted || ctx.state.stop_launch_silently() {
        return;
    }
    let Some(id) = ctx.active.as_ref().map(|active| active.logical_session_id) else {
        return;
    };
    if has_no_prompt(ctx.store, id).await {
        leave_session(ctx.active, ctx.bridge, ctx.store, ctx.state).await;
        clear_to_disconnected_draft(ctx.state);
    }
}
