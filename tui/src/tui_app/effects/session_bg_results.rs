use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::{app, bridge};
use crate::tui_app::background::{BgResult, spawn_reload_setup};
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult, finalize_active};
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) struct SessionBgContext<'a> {
    pub active: &'a mut Option<ActiveSession>,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a Option<(String, String)>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bg_tx: &'a mpsc::UnboundedSender<BgResult>,
    pub state: &'a mut TuiState,
}

pub(crate) async fn apply_session_bg_result(result: SessionBgResult, ctx: SessionBgContext<'_>) {
    let SessionBgContext {
        active,
        bridge,
        bridge_config,
        store,
        local_cwd,
        bg_tx,
        state,
    } = ctx;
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
                        state.composer.editor.set_text(text);
                    }
                }
                Ok(launched) => {
                    if let Some(old) = active.as_ref()
                        && !old.live.is_idle().await
                    {
                        launched.launched.session.shutdown().await;
                        if let Some(text) = initial_prompt {
                            state.composer.editor.set_text(text);
                        }
                        state.set_toast(t!(app::LAUNCH_DISCARDED).into_owned(), ToastKind::Error);
                        return;
                    }
                    if let Some(old_bridge) = bridge.take() {
                        old_bridge.cancel.cancel();
                        state.notifications.bridge_active = false;
                    }
                    if let Some(old) = active.take() {
                        old.shutdown().await;
                    }
                    let started = finalize_active(*launched, store, state).await;
                    if let Some(text) = initial_prompt
                        && let Err(error) = started.live.submit(text.clone()).await
                    {
                        state.composer.editor.set_text(text);
                        state.set_toast(
                            t!(app::PROMPT_ERROR, error = error).into_owned(),
                            ToastKind::Error,
                        );
                    }
                    let queued = std::mem::take(&mut state.session.queued_launch_prompts);
                    for text in queued {
                        if let Err(error) = started.live.submit(text.clone()).await {
                            state.session.queued_launch_prompts.push(text);
                            state.set_toast(
                                t!(app::QUEUED_PROMPT_ERROR, error = error).into_owned(),
                                ToastKind::Error,
                            );
                            break;
                        }
                    }
                    if let Some((host, token)) = bridge_config.clone() {
                        match open_bridge(
                            &started,
                            store,
                            local_cwd,
                            &state.session.harness,
                            host,
                            token,
                        )
                        .await
                        {
                            Ok(opened) => {
                                state.notifications.bridge_active = true;
                                *bridge = Some(opened);
                            }
                            Err(error) => {
                                state.set_toast(
                                    t!(bridge::ATTACH_FAILED, error = error).into_owned(),
                                    ToastKind::Error,
                                );
                            }
                        }
                    }
                    *active = Some(started);
                    state.overlay.overlay = None;
                    state.set_toast(notice, ToastKind::Success);
                }
                Err(error) => {
                    if let Some(text) = initial_prompt {
                        state.composer.editor.set_text(text);
                    }
                    state.set_toast(
                        t!(app::LAUNCH_FAILED, error = error).into_owned(),
                        ToastKind::Error,
                    );
                    if active.is_none() && state.session.harness.is_empty() {
                        let snapshot = state.session.cached_setup.clone().unwrap_or_default();
                        let mut connect =
                            crate::tui_app::connect_state::ConnectScreen::from_snapshot(
                                snapshot, false,
                            );
                        connect.loading = true;
                        connect.status = t!(app::LAUNCH_FAILED, error = error).into_owned();
                        connect.status_is_error = true;
                        state.overlay.overlay = Some(Overlay::Connect(Box::new(connect)));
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
                        state.session.controls = live.live.controls().await;
                        if let Some(mode) = live.live.active_mode().await {
                            state.session.approval_mode = mode;
                        }
                    }
                    state.session.harness = target.clone();
                    state.streaming.workers.clear();
                    if let Some(Err(error)) = post_model_outcome {
                        state.set_toast(
                            t!(app::SWITCHED_MODEL_FAILED, target = target, error = error)
                                .into_owned(),
                            ToastKind::Error,
                        );
                    } else {
                        state.set_toast(
                            t!(app::SWITCHED_TO, target = target).into_owned(),
                            ToastKind::Success,
                        );
                    }
                }
                Err(error) => {
                    state.set_toast(
                        t!(app::SWITCH_FAILED, error = error).into_owned(),
                        ToastKind::Error,
                    );
                }
            }
        }
    }
}
