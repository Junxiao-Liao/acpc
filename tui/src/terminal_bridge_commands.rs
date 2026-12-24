use acpc_core::approvals::DecisionBroker;
use acpc_core::handoff::{HandoffSource, prepare_switch};
use acpc_core::model_effort::persist_remembered_thought_level;
use acpc_core::turn_queue::TurnQueue;
use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, LocalEventStore, Session};
use acpc_protocol::remote_work::{BridgeClientMessage, BridgeServerMessage};
use serde_json::json;
use uuid::Uuid;

use crate::remote_bridge::{
    BridgeCommand, BridgeRegistration, LiveBridge, error_payload, reply_bridge, start_bridge,
    workspace_files_payload,
};
use rust_i18n::t;

use crate::strings::bridge;
use crate::strings::cli;
use crate::terminal_session::TerminalSessionContext;

pub(super) async fn open_plain_bridge(
    session: &Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &TerminalSessionContext,
) -> Option<LiveBridge> {
    let host_origin = context.bridge_host.clone()?;
    let bearer_token = context.bridge_token.clone()?;
    let registration = BridgeRegistration {
        host_origin,
        bearer_token,
        logical_session_id,
        title: t!(bridge::WORK_TITLE, harness = context.current_harness).into_owned(),
        harness: context.current_harness.clone(),
        cwd: context.local_cwd.display().to_string(),
        controls: session.controls().clone(),
    };
    match start_bridge(registration, store.clone()).await {
        Ok(bridge) => {
            eprintln!("{}", t!(bridge::STATUS_CONNECTED));
            Some(bridge)
        }
        Err(error) => {
            eprintln!("{}", t!(bridge::CONNECT_FAILED, error = error));
            None
        }
    }
}

pub(super) async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn handle_plain_bridge_command(
    cmd: BridgeCommand,
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    queue: &TurnQueue,
    broker: &mut DecisionBroker,
    context: &mut TerminalSessionContext,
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
            handle_switch(
                session,
                store,
                logical_session_id,
                context,
                &format!("/switch {harness}"),
                broker,
            )
            .await;
            let ok = context.current_harness.as_str() == harness.as_str();
            if ok {
                let _ = cmd
                    .reply
                    .send(BridgeClientMessage::Controls {
                        controls: session.controls().clone(),
                    })
                    .await;
            }
            reply_bridge(
                &cmd.reply,
                request_id,
                ok,
                json!({"harness": context.current_harness.as_str()}),
            )
            .await;
        }
        BridgeServerMessage::SetModel {
            request_id,
            model_id,
            tier,
        } => match bridge_tier(tier) {
            Some(tier) => {
                let Some(harness_id) = context.tier_harness(tier) else {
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
            None => match session.set_model(&model_id).await {
                Ok(()) => {
                    let _ = cmd
                        .reply
                        .send(BridgeClientMessage::Controls {
                            controls: session.controls().clone(),
                        })
                        .await;
                    reply_bridge(&cmd.reply, request_id, true, json!({"model": model_id})).await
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
                let Some(harness_id) = context.tier_harness(tier) else {
                    reply_bridge(
                        &cmd.reply,
                        request_id,
                        false,
                        error_payload(&t!(bridge::ERROR_TIER_NOT_ACTIVE)),
                    )
                    .await;
                    return;
                };
                let saved = store.get_tier_preferences(tier, &harness_id).await.ok();
                let preference_model_id = saved
                    .as_ref()
                    .and_then(|values| values.model_id.clone());
                let effort_model_id = preference_model_id
                    .clone()
                    .unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
                match store
                    .set_tier_model_effort(
                        tier,
                        &harness_id,
                        &effort_model_id,
                        thought_level.trim(),
                    )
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
                                "model_id": preference_model_id,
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
            None => match session.set_thought_level(&thought_level).await {
                Ok(()) => {
                    persist_remembered_thought_level(
                        session,
                        store,
                        logical_session_id,
                        &thought_level,
                    )
                    .await;
                    let _ = cmd
                        .reply
                        .send(BridgeClientMessage::Controls {
                            controls: session.controls().clone(),
                        })
                        .await;
                    reply_bridge(
                        &cmd.reply,
                        request_id,
                        true,
                        json!({"thought_level": thought_level}),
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
            },
        },
        BridgeServerMessage::SetMode {
            request_id,
            mode_id,
        } => {
            let (choices, native) = session.controls().effective_mode_choices();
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
                session.set_mode(&resolved).await
            } else {
                Ok(resolved.clone())
            };
            match result {
                Ok(applied) => {
                    broker
                        .set_policy(session.controls().classify_mode(&applied))
                        .await;
                    if let Ok(mut settings) = store.load_settings().await {
                        settings.approval_mode = applied.clone();
                        let _ = store.save_settings(&settings).await;
                    }
                    let _ = cmd
                        .reply
                        .send(BridgeClientMessage::Controls {
                            controls: session.controls().clone(),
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
        BridgeServerMessage::GetForm {
            request_id,
            decision_id,
        } => match broker.form(decision_id).await {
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
        BridgeServerMessage::SearchFiles {
            request_id,
            q,
            limit,
        } => {
            let reply = cmd.reply;
            let root = context.local_cwd.clone();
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

pub(super) async fn handle_switch(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    context: &mut TerminalSessionContext,
    command: &str,
    broker: &mut DecisionBroker,
) {
    let Some(next) = command.strip_prefix("/switch ") else {
        eprintln!("{}", t!(cli::PLAIN_SWITCH_INVALID_HARNESS));
        return;
    };
    let next = next.trim();
    if next.is_empty()
        || next == context.current_harness.as_str()
        || next.chars().any(char::is_control)
    {
        eprintln!("{}", t!(cli::PLAIN_SWITCH_INVALID_HARNESS));
        return;
    }
    let registry = match store.load_registry().await {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("{}", t!(cli::PLAIN_SWITCH_FAILED, error = error));
            return;
        }
    };
    match prepare_switch(
        store,
        logical_session_id,
        &registry,
        &context.local_cwd,
        HandoffSource {
            harness_id: context.current_harness.as_str(),
            is_local: true,
        },
        next,
        context.orchestration.clone(),
    )
    .await
    {
        Ok(target) => {
            let old = std::mem::replace(session, target);
            old.shutdown().await;
            context.current_harness = next.to_owned();
            *broker = DecisionBroker::new(store.clone(), logical_session_id);
            eprintln!("{}", t!(cli::PLAIN_HARNESS_SWITCHED, harness = next));
        }
        Err(error) => eprintln!("{}", t!(cli::PLAIN_SWITCH_FAILED, error = error)),
    }
}

fn bridge_tier(tier: Option<String>) -> Option<acpc_protocol::orchestration::Tier> {
    let parsed = tier
        .as_deref()
        .and_then(acpc_protocol::orchestration::Tier::parse)?;
    (parsed != acpc_protocol::orchestration::Tier::Lead).then_some(parsed)
}
