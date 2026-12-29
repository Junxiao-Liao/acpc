use std::time::Duration;

use acpc_core::local_events::lineage::turn_index;
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::events::SessionEvent;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::history_actions::{STOPPING_IS_AWAITED_FOR, leave_session};
use crate::tui_app::history_view::clear_to_disconnected_draft;

pub(crate) struct ActiveSession {
    pub live: LiveSession,
    pub logical_session_id: Uuid,
    pub decision_events: Option<broadcast::Receiver<SessionEvent>>,
    pub is_kept_without_prompts: bool,
}

impl ActiveSession {
    pub(crate) async fn shutdown(self) {
        self.live.stop().await;
    }

    pub(crate) fn stop_in_background(self) -> JoinHandle<()> {
        tokio::spawn(self.shutdown())
    }

    pub(crate) async fn leave(self, store: &LocalEventStore, stopping_is_awaited_for: Duration) {
        let id = self.logical_session_id;
        let may_forget = !self.is_kept_without_prompts;
        let _ = timeout(stopping_is_awaited_for, self.stop_in_background()).await;
        if may_forget && has_no_prompt(store, id).await {
            let _ = store.delete_session(id).await;
        }
    }
}

pub(crate) async fn wait_until_stopped(stopping: Option<JoinHandle<()>>) {
    if let Some(stopping) = stopping {
        let _ = timeout(STOPPING_IS_AWAITED_FOR, stopping).await;
    }
}

async fn has_no_prompt(store: &LocalEventStore, id: Uuid) -> bool {
    turn_index(store, id)
        .await
        .is_ok_and(|turns| turns.is_empty())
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
