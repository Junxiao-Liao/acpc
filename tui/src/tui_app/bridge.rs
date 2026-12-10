use acpc_core::approvals::DecisionBroker;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::remote_work::BridgeServerMessage;
use serde_json::json;
use uuid::Uuid;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
};
use crate::terminal_session::TerminalSessionContext;
use crate::tui_app::perform_switch;
use crate::tui_app::state::TuiState;

pub(super) async fn open_bridge(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &TerminalSessionContext<'_>,
) -> Option<LiveBridge> {
    let host_origin = context.bridge_host.clone()?;
    let bearer_token = context.bridge_token.clone()?;
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id,
        title: format!("TUI {}", context.current_harness),
        harness: context.current_harness.clone(),
        cwd: context.local_cwd.display().to_string(),
        controls: session.controls().clone(),
    };
    start_bridge(registration, (*store).clone()).await.ok()
}

pub(super) async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn handle_idle_command(
    cmd: BridgeCommand,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &mut DecisionBroker,
    context: &mut TerminalSessionContext<'_>,
    state: &mut TuiState,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => match queue.submit(text).await {
            Ok(turn_id) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"turn_id": turn_id})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = queue.cancel_active(turn_id).await.unwrap_or(false);
            reply_bridge(
                &cmd.reply,
                request_id,
                true,
                json!({"requested": requested}),
            )
            .await;
        }
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve_form(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::SwitchHarness {
            request_id,
            harness,
        } => {
            perform_switch(
                session,
                store,
                logical_session_id,
                context,
                &harness,
                broker,
                state,
            )
            .await;
            let ok = state.harness == harness;
            reply_bridge(
                &cmd.reply,
                request_id,
                ok,
                json!({"harness": state.harness}),
            )
            .await;
        }
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
        } => match session.set_model(&model_id).await {
            Ok(()) => {
                state.controls = session.controls().clone();
                reply_bridge(&cmd.reply, request_id, true, json!({"model": model_id})).await;
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}

pub(super) async fn handle_active_command(
    cmd: BridgeCommand,
    queue: &TurnQueue,
    broker: &DecisionBroker,
    active_turn_id: Uuid,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => match queue.submit(text).await {
            Ok(turn_id) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"turn_id": turn_id})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = if turn_id == active_turn_id {
                queue.cancel_active(turn_id).await.unwrap_or(false)
            } else {
                false
            };
            reply_bridge(
                &cmd.reply,
                request_id,
                true,
                json!({"requested": requested}),
            )
            .await;
        }
        BridgeServerMessage::ResolvePermission {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::ResolveForm {
            request_id,
            decision_id,
            decision,
        } => match broker.resolve_form(decision_id, decision).await {
            Ok(status) => {
                reply_bridge(&cmd.reply, request_id, true, json!({"status": status})).await
            }
            Err(error) => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&error.to_string()),
                )
                .await
            }
        },
        BridgeServerMessage::SwitchHarness { request_id, .. }
        | BridgeServerMessage::SetModel { request_id, .. } => {
            reply_bridge(
                &cmd.reply,
                request_id,
                false,
                error_payload("turn is active"),
            )
            .await;
        }
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}
