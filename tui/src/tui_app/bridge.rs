use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use serde_json::json;
use tokio::sync::mpsc;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::session_ops::SwitchHarnessRequest;
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult, spawn_switch_harness};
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
        controls: active.live.controls().await,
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
    sess_tx: &mpsc::UnboundedSender<SessionBgResult>,
) {
    match cmd.message {
        BridgeServerMessage::SubmitPrompt { request_id, text } => {
            match active.live.submit(text).await {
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
            let requested = active.live.cancel(turn_id).await.unwrap_or(false);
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
        } => match active.live.broker().resolve(decision_id, decision).await {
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
        } => match active
            .live
            .broker()
            .resolve_form(decision_id, decision)
            .await
        {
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
            let (op_id, cancel) = state.start_pending_op(
                PendingOpKind::SwitchingHarness,
                format!("Switching to '{harness}'..."),
            );
            spawn_switch_harness(
                store.clone(),
                SwitchHarnessRequest {
                    op_id,
                    live: active.live.clone(),
                    local_cwd: local_cwd.to_path_buf(),
                    target: harness,
                    post_model: None,
                    bridge_reply: Some((cmd.reply.clone(), request_id)),
                },
                cancel,
                sess_tx.clone(),
            );
        }
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
        } => match active.live.set_model(model_id.clone()).await {
            Ok(()) => {
                state.controls = active.live.controls().await;
                let _ = cmd
                    .reply
                    .send(BridgeClientMessage::Controls {
                        controls: state.controls.clone(),
                    })
                    .await;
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
        BridgeServerMessage::SetThoughtLevel {
            request_id,
            thought_level,
        } => match active.live.set_thought_level(thought_level.clone()).await {
            Ok(()) => {
                state.controls = active.live.controls().await;
                let _ = cmd
                    .reply
                    .send(BridgeClientMessage::Controls {
                        controls: state.controls.clone(),
                    })
                    .await;
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    true,
                    json!({"thought_level": thought_level}),
                )
                .await;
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
        BridgeServerMessage::GetForm {
            request_id,
            decision_id,
        } => match active.live.broker().form(decision_id).await {
            Some(form) => reply_bridge(&cmd.reply, request_id, true, json!(form)).await,
            None => {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload("form unavailable"),
                )
                .await
            }
        },
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}
