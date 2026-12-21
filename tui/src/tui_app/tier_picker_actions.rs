use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_protocol::orchestration::Tier;
use tokio::sync::mpsc;

use crate::tui_app::background::{
    BgResult, PendingOpKind, ProbeRequest, spawn_probe_harness, spawn_reload_setup,
};
use crate::tui_app::overlay_state::{Overlay, SetupScreen, SetupStep};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn spawn_picker_probe(
    store: &LocalEventStore,
    state: &mut TuiState,
    local_cwd: &Path,
    harness_id: String,
    model_id: Option<String>,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
) {
    let found = state.cached_setup.as_ref().and_then(|snap| {
        snap.harnesses
            .iter()
            .find(|(id, _)| id == &harness_id)
            .map(|(_, h)| h.clone())
    });
    let harness = match found {
        Some(h) => Some(h),
        None => store
            .load_registry()
            .await
            .ok()
            .and_then(|reg| reg.harness(&harness_id).ok().cloned()),
    };
    if let Some(harness) = harness {
        let (op_id, cancel) = state.start_pending_op(
            PendingOpKind::ProbingHarness(harness_id.clone()),
            format!("Probing '{harness_id}'..."),
        );
        spawn_probe_harness(
            store.clone(),
            ProbeRequest {
                op_id,
                label: harness_id.clone(),
                harness_id: Some(harness_id),
                harness,
                local_cwd: local_cwd.to_path_buf(),
                in_form: false,
                model_id,
            },
            cancel,
            bg_tx.clone(),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_setup_step(
    store: &LocalEventStore,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
    first_run: bool,
    step: SetupStep,
) {
    let snapshot = state.cached_setup.clone().unwrap_or_default();
    let mut setup = SetupScreen::from_snapshot(
        snapshot,
        first_run,
        step,
        &state.harness,
        state.controls.current_model.as_deref(),
    );
    setup.loading = true;
    state.overlay = Some(Overlay::Setup(Box::new(setup)));
    let op_id = if state.pending_op.is_none() {
        let (op_id, _) = state.start_pending_op(PendingOpKind::LoadingSetup, "Loading setup...");
        Some(op_id)
    } else {
        None
    };
    spawn_reload_setup(op_id, store.clone(), bg_tx.clone());
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn select_tier_model(
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    tier: Tier,
    harness_id: String,
    model_id: String,
    effort: Option<String>,
) {
    let mut live_note = None::<String>;
    if tier == Tier::Lead
        && let Some(live) = active.as_mut()
    {
        match live.live.set_model(model_id.clone()).await {
            Ok(()) => {
                state.controls = live.live.controls().await;
                if let Some(level) = effort.as_deref()
                    && let Err(error) = live.live.set_thought_level(level.to_owned()).await
                {
                    live_note = Some(format!("effort apply failed: {error}"));
                }
                state.controls = live.live.controls().await;
            }
            Err(error) => {
                live_note = Some(format!("live apply failed: {error}"));
            }
        }
    }
    match store
        .set_tier_preferences(tier, &harness_id, Some(&model_id), effort.as_deref(), None)
        .await
    {
        Ok(values) => {
            if let Some(snapshot) = state.cached_setup.as_mut() {
                snapshot
                    .tier_preferences
                    .insert((tier, harness_id.clone()), values);
                if let Some(effort) = effort.as_ref() {
                    snapshot
                        .harness_model_efforts
                        .entry(harness_id.clone())
                        .or_default()
                        .insert(model_id.clone(), effort.clone());
                }
                if tier == Tier::Lead {
                    let live_options = state
                        .controls
                        .thought_level_option()
                        .and_then(|option| option.select_options().map(<[_]>::to_vec))
                        .unwrap_or_default();
                    snapshot
                        .harness_model_effort_options
                        .entry(harness_id.clone())
                        .or_default()
                        .insert(model_id.clone(), live_options);
                }
            }
            if tier == Tier::Lead {
                state.controls.current_model = Some(model_id.clone());
            }
            let scope = if tier == Tier::Lead && active.is_some() {
                "applied"
            } else {
                "saved for next launch"
            };
            let kind = if live_note.is_some() {
                ToastKind::Error
            } else {
                ToastKind::Success
            };
            let toast = match live_note {
                Some(note) => {
                    format!("{} model {model_id} {scope}; {note}", tier.label())
                }
                None => format!("{} model {model_id} {scope}.", tier.label()),
            };
            state.set_toast(toast, kind);
        }
        Err(error) => {
            state.set_toast(
                format!("Model preference save failed: {error}"),
                ToastKind::Error,
            );
        }
    }
}
