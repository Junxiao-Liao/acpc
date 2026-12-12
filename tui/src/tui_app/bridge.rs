use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::approvals::DecisionBroker;
use acpc_core::turn_queue::TurnQueue;
use acpc_protocol::remote_work::BridgeServerMessage;
use serde_json::json;
use uuid::Uuid;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
};
use crate::tui_app::session_ops::{ActiveSession, perform_switch};
use crate::tui_app::state::TuiState;

pub(super) async fn open_bridge(
    active: &ActiveSession,
    store: &LocalEventStore,
    local_cwd: &Path,
    harness: &str,
    host_origin: String,
    bearer_token: String,
) -> anyhow::Result<LiveBridge> {
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id: active.logical_session_id,
        title: format!("TUI {harness}"),
        harness: harness.to_owned(),
        cwd: local_cwd.display().to_string(),
        controls: active.session.controls().clone(),
    };
    start_bridge(registration, store.clone()).await
}

pub(super) async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn handle_idle_command(
    cmd: BridgeCommand,
    active: &mut ActiveSession,
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => {
            match active.queue.submit(text).await {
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
            }
        }
        BridgeServerMessage::CancelTurn {
            request_id,
            turn_id,
        } => {
            let requested = active.queue.cancel_active(turn_id).await.unwrap_or(false);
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
        } => match active.broker.resolve(decision_id, decision).await {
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
        } => match active.broker.resolve_form(decision_id, decision).await {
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
            perform_switch(active, store, local_cwd, &harness, state).await;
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
        } => match active.session.set_model(&model_id).await {
            Ok(()) => {
                state.controls = active.session.controls().clone();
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
