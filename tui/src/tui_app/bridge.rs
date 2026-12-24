use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use serde_json::json;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
    workspace_files_payload,
};
use crate::strings::{app, bridge};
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
        title: t!(bridge::WORK_TITLE, harness = harness).into_owned(),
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
                t!(app::OP_SWITCHING, id = harness).into_owned(),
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
            tier,
        } => match bridge_tier(tier) {
            Some(tier) => {
                let harness_id = bridge_tier_harness(store, tier).await;
                let Some(harness_id) = harness_id else {
                    reply_bridge(
                        &cmd.reply,
                        request_id,
                        false,
                        error_payload(&t!(bridge::ERROR_TIER_NOT_ACTIVE)),
                    )
                    .await;
                    return;
                };
                match store
                    .set_tier_preferences(tier, &harness_id, Some(model_id.trim()), None, None)
                    .await
                {
                    Ok(saved) => {
                        reply_bridge(
                            &cmd.reply,
                            request_id,
                            true,
                            json!({
                                "tier": tier.as_str(),
                                "harness_id": harness_id,
                                "model_id": saved.model_id,
                                "effort": saved.effort,
                                "revision": saved.revision,
                                "applied": "next-assignment",
                            }),
                        )
                        .await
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
            None => match active.live.set_model(model_id.clone()).await {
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
        },
        BridgeServerMessage::SetThoughtLevel {
            request_id,
            thought_level,
            tier,
        } => match bridge_tier(tier) {
            Some(tier) => {
                let harness_id = bridge_tier_harness(store, tier).await;
                let Some(harness_id) = harness_id else {
                    reply_bridge(
                        &cmd.reply,
                        request_id,
                        false,
                        error_payload(&t!(bridge::ERROR_TIER_NOT_ACTIVE)),
                    )
                    .await;
                    return;
                };
                let model_id = store
                    .get_tier_preferences(tier, &harness_id)
                    .await
                    .ok()
                    .and_then(|values| values.model_id);
                let Some(model_id) = model_id else {
                    reply_bridge(
                        &cmd.reply,
                        request_id,
                        false,
                        error_payload(&t!(bridge::ERROR_SELECT_MODEL_FIRST)),
                    )
                    .await;
                    return;
                };
                match store
                    .set_tier_model_effort(tier, &harness_id, &model_id, thought_level.trim())
                    .await
                {
                    Ok(()) => {
                        let saved = store.get_tier_preferences(tier, &harness_id).await.ok();
                        reply_bridge(
                            &cmd.reply,
                            request_id,
                            true,
                            json!({
                                "tier": tier.as_str(),
                                "harness_id": harness_id,
                                "model_id": model_id,
                                "effort": saved.and_then(|values| values.effort),
                                "applied": "next-assignment",
                            }),
                        )
                        .await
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
            None => match active.live.set_thought_level(thought_level.clone()).await {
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
                    error_payload(&t!(bridge::ERROR_FORM_UNAVAILABLE)),
                )
                .await
            }
        },
        BridgeServerMessage::SetMode {
            request_id,
            mode_id,
        } => {
            let (choices, native) = active.live.controls().await.effective_mode_choices();
            let Some(resolved) =
                acpc_protocol::approval_mode::match_requested_mode(&mode_id, &choices)
                    .map(str::to_owned)
            else {
                reply_bridge(
                    &cmd.reply,
                    request_id,
                    false,
                    error_payload(&t!(bridge::ERROR_UNKNOWN_MODE)),
                )
                .await;
                return;
            };
            let result = if native {
                active
                    .live
                    .set_mode(resolved.clone())
                    .await
                    .map(|_| resolved.clone())
            } else {
                Ok(resolved.clone())
            };
            match result {
                Ok(applied) => {
                    active
                        .live
                        .broker()
                        .set_policy(acpc_protocol::approval_mode::classify_mode_id(&applied))
                        .await;
                    if let Ok(mut settings) = store.load_settings().await {
                        settings.approval_mode = applied.clone();
                        let _ = store.save_settings(&settings).await;
                    }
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
                        json!({"mode_id": applied, "persisted": true}),
                    )
                    .await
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
        BridgeServerMessage::SearchFiles {
            request_id,
            q,
            limit,
        } => {
            let reply = cmd.reply;
            let root = local_cwd.to_path_buf();
            tokio::spawn(async move {
                match workspace_files_payload(&root, &q, limit).await {
                    Ok(payload) => reply_bridge(&reply, request_id, true, payload).await,
                    Err(error) => {
                        reply_bridge(&reply, request_id, false, error_payload(&error)).await
                    }
                }
            });
        }
        BridgeServerMessage::Registered { .. } | BridgeServerMessage::Close => {}
    }
}

fn bridge_tier(tier: Option<String>) -> Option<acpc_protocol::orchestration::Tier> {
    let parsed = tier
        .as_deref()
        .and_then(acpc_protocol::orchestration::Tier::parse)?;
    (parsed != acpc_protocol::orchestration::Tier::Lead).then_some(parsed)
}

async fn bridge_tier_harness(
    store: &acpc_core::LocalEventStore,
    tier: acpc_protocol::orchestration::Tier,
) -> Option<String> {
    let settings = store.load_settings().await.ok()?;
    let orchestration = settings.active_orchestration();
    match tier {
        acpc_protocol::orchestration::Tier::Lead => settings.lead_harness,
        acpc_protocol::orchestration::Tier::Middle => orchestration.and_then(|orch| orch.middle),
        acpc_protocol::orchestration::Tier::Worker => orchestration.map(|orch| orch.worker),
    }
}
