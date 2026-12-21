use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use crate::remote_bridge::LiveBridge;
use crate::tui_app::background::{BgResult, spawn_reload_setup};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep};
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult, finalize_active};
use crate::tui_app::state::{ToastKind, TuiState};

#[allow(clippy::too_many_arguments)]
pub async fn apply_session_bg_result(
    result: SessionBgResult,
    active: &mut Option<ActiveSession>,
    bridge: &mut Option<LiveBridge>,
    bridge_config: &Option<(String, String)>,
    store: &LocalEventStore,
    local_cwd: &Path,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
) {
    match result {
        SessionBgResult::Started {
            op_id,
            outcome,
            notice,
            initial_prompt,
        } => {
            let current = state.finish_pending_op(op_id);
            match outcome {
                Ok(launched) if !current => {
                    launched.launched.session.shutdown().await;
                    if let Some(text) = initial_prompt {
                        state.editor.set_text(text);
                    }
                }
                Ok(launched) => {
                    if let Some(old) = active.as_ref()
                        && !old.live.is_idle().await
                    {
                        launched.launched.session.shutdown().await;
                        if let Some(text) = initial_prompt {
                            state.editor.set_text(text);
                        }
                        state.set_toast(
                            "Existing session has active or queued work; launch discarded.",
                            ToastKind::Error,
                        );
                        return;
                    }
                    if let Some(old_bridge) = bridge.take() {
                        old_bridge.cancel.cancel();
                        state.bridge_active = false;
                    }
                    if let Some(old) = active.take() {
                        old.shutdown().await;
                    }
                    let started = finalize_active(*launched, store, state).await;
                    if let Some(text) = initial_prompt
                        && let Err(error) = started.live.submit(text.clone()).await
                    {
                        state.editor.set_text(text);
                        state.set_toast(format!("Prompt error: {error}"), ToastKind::Error);
                    }
                    let queued = std::mem::take(&mut state.queued_launch_prompts);
                    for text in queued {
                        if let Err(error) = started.live.submit(text.clone()).await {
                            state.queued_launch_prompts.push(text);
                            state.set_toast(
                                format!("Queued prompt error: {error}"),
                                ToastKind::Error,
                            );
                            break;
                        }
                    }
                    if let Some((host, token)) = bridge_config.clone() {
                        match open_bridge(&started, store, local_cwd, &state.harness, host, token)
                            .await
                        {
                            Ok(opened) => {
                                state.bridge_active = true;
                                *bridge = Some(opened);
                            }
                            Err(error) => {
                                state.set_toast(
                                    format!("Bridge attach failed: {error}"),
                                    ToastKind::Error,
                                );
                            }
                        }
                    }
                    *active = Some(started);
                    state.overlay = None;
                    state.set_toast(notice, ToastKind::Success);
                }
                Err(error) => {
                    if let Some(text) = initial_prompt {
                        state.editor.set_text(text);
                    }
                    state.set_toast(format!("Launch failed: {error}"), ToastKind::Error);
                    if active.is_none() && state.harness.is_empty() {
                        let snapshot = state.cached_setup.clone().unwrap_or_default();
                        let mut setup = SetupScreen::from_snapshot(
                            snapshot,
                            true,
                            SetupStep::Harnesses,
                            "",
                            None,
                        );
                        setup.loading = true;
                        setup.status = format!("Launch failed: {error}");
                        setup.status_is_error = true;
                        state.overlay = Some(Overlay::Setup(Box::new(setup)));
                        spawn_reload_setup(None, store.clone(), bg_tx.clone());
                    }
                }
            }
        }
        SessionBgResult::Switched {
            op_id,
            target,
            outcome,
            post_model_outcome,
        } => {
            state.finish_pending_op(op_id);
            match outcome {
                Ok(()) => {
                    if let Some(live) = active.as_ref() {
                        state.controls = live.live.controls().await;
                    }
                    state.harness = target.clone();
                    state.workers.clear();
                    if let Some(Err(error)) = post_model_outcome {
                        state.set_toast(
                            format!("Switched to {target}; model update failed: {error}"),
                            ToastKind::Error,
                        );
                    } else {
                        state.set_toast(format!("Switched to {target}."), ToastKind::Success);
                    }
                }
                Err(error) => {
                    state.set_toast(format!("Switch failed: {error}"), ToastKind::Error);
                }
            }
        }
    }
}
