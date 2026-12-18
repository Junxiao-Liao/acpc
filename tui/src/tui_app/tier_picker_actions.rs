use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_protocol::orchestration::Tier;
use tokio::sync::mpsc;

use crate::tui_app::actions::QuickSetup;
use crate::tui_app::background::{
    BgResult, PendingOpKind, ProbeRequest, spawn_load_harness_models, spawn_probe_harness,
    spawn_reload_setup,
};
use crate::tui_app::overlay_state::{HarnessForm, HarnessPane, Overlay, SetupScreen, SetupStep};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn spawn_picker_probe(
    store: &LocalEventStore,
    state: &mut TuiState,
    local_cwd: &Path,
    harness_id: String,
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
    quick: Option<QuickSetup>,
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
    match quick {
        Some(QuickSetup::Command) => setup.form = Some(Box::new(HarnessForm::empty())),
        Some(QuickSetup::Registry) => setup.active_pane = HarnessPane::Registry,
        None => {}
    }
    state.overlay = Some(Overlay::Setup(Box::new(setup)));
    let op_id = if state.pending_op.is_none() {
        let (op_id, _) = state.start_pending_op(PendingOpKind::LoadingSetup, "Loading setup...");
        Some(op_id)
    } else {
        None
    };
    spawn_reload_setup(op_id, store.clone(), bg_tx.clone());
}

pub(crate) async fn open_tier_model_picker(
    state: &mut TuiState,
    store: &LocalEventStore,
    local_cwd: &Path,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    tier: Tier,
    query: String,
) {
    let Some(harness_id) = crate::tui_app::preference_actions::tier_harness(state, tier) else {
        state.set_toast(
            format!(
                "{} tier is not active in the current topology.",
                tier.label()
            ),
            ToastKind::Info,
        );
        return;
    };
    let mut models = if tier == Tier::Lead {
        state.controls.models.clone()
    } else {
        Vec::new()
    };
    let mut needs_load = false;
    if models.is_empty() {
        if let Some(cached) = state
            .cached_setup
            .as_ref()
            .and_then(|snap| snap.harness_models.get(&harness_id))
        {
            models = cached.clone();
        } else {
            needs_load = true;
        }
    }
    let effort_options =
        crate::tui_app::preference_actions::tier_effort_options(state, tier, &harness_id);
    let preferred_effort = state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| {
            snapshot
                .tier_preferences
                .get(&(tier, harness_id.clone()))
                .and_then(|preference| preference.effort.clone())
        })
        .or_else(|| {
            (tier == Tier::Lead)
                .then(|| {
                    state
                        .controls
                        .thought_level_option()
                        .and_then(|option| option.current_value_str().map(str::to_owned))
                })
                .flatten()
        });
    let effort_selected = preferred_effort
        .as_deref()
        .and_then(|current| {
            effort_options.iter().position(|choice| {
                choice.value.eq_ignore_ascii_case(current)
                    || choice.name.eq_ignore_ascii_case(current)
            })
        })
        .unwrap_or(0);
    let current_model = if tier == Tier::Lead {
        state.controls.current_model.clone()
    } else {
        state.cached_setup.as_ref().and_then(|snapshot| {
            snapshot
                .tier_preferences
                .get(&(tier, harness_id.clone()))
                .and_then(|preference| preference.model_id.clone())
        })
    };
    let picker = crate::tui_app::overlay_state::ModelPickerState {
        title: format!("{} model · {}", tier.label(), harness_id),
        harness_id: harness_id.clone(),
        models,
        current_model,
        effort_options,
        effort_selected,
        loading: needs_load,
        query: crate::tui_app::text_input::TextInput::new(query),
        selected: 0,
        scroll: 0,
        allow_save_default: false,
        target: crate::tui_app::overlay_state::ModelPickerTarget::SessionTier(tier),
        return_to_setup: None,
    };
    let needs_probe = picker.effort_options.is_empty() || picker.models.is_empty();
    state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
    if needs_load {
        let (op_id, _) = state.start_pending_op(PendingOpKind::LoadingModels, "Loading models...");
        spawn_load_harness_models(op_id, store.clone(), harness_id.clone(), bg_tx.clone());
    } else if needs_probe {
        if let Some(Overlay::ModelPicker(picker)) = state.overlay.as_mut() {
            picker.loading = true;
        }
        spawn_picker_probe(store, state, local_cwd, harness_id, bg_tx).await;
    }
}

pub(crate) async fn open_tier_effort_picker(
    active: Option<&mut ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    tier: Tier,
    typed: Option<String>,
) {
    let Some(harness_id) = crate::tui_app::preference_actions::tier_harness(state, tier) else {
        state.set_toast(
            format!(
                "{} tier is not active in the current topology.",
                tier.label()
            ),
            ToastKind::Info,
        );
        return;
    };
    let options = crate::tui_app::preference_actions::tier_effort_options(state, tier, &harness_id);
    if options.is_empty() {
        state.set_toast(
            format!("No probed effort levels for '{harness_id}'; open its model picker to probe."),
            ToastKind::Info,
        );
        return;
    }
    let model_id = if tier == Tier::Lead {
        state.controls.current_model.clone()
    } else {
        None
    }
    .or_else(|| {
        state.cached_setup.as_ref().and_then(|snapshot| {
            snapshot
                .tier_preferences
                .get(&(tier, harness_id.clone()))
                .and_then(|preference| preference.model_id.clone())
        })
    });
    if model_id.is_none() {
        state.set_toast(
            format!("Select a {} model before setting effort.", tier.label()),
            ToastKind::Info,
        );
        return;
    }
    if let Some(typed) = typed {
        match options
            .iter()
            .find(|choice| {
                choice.value.eq_ignore_ascii_case(&typed)
                    || choice.name.eq_ignore_ascii_case(&typed)
            })
            .map(|choice| choice.value.clone())
        {
            Some(level) => {
                apply_tier_effort(
                    active,
                    store,
                    state,
                    tier,
                    &harness_id,
                    model_id.as_deref(),
                    &level,
                )
                .await;
            }
            None => {
                let valid = options
                    .iter()
                    .map(|choice| choice.value.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                state.set_toast(
                    format!("Unknown effort '{typed}'. Use one of: {valid}"),
                    ToastKind::Error,
                );
            }
        }
        return;
    }
    let current = state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| {
            snapshot
                .tier_preferences
                .get(&(tier, harness_id.clone()))
                .and_then(|preference| preference.effort.clone())
        })
        .or_else(|| {
            if tier == Tier::Lead {
                state
                    .controls
                    .thought_level_option()
                    .and_then(|option| option.current_value_str().map(str::to_owned))
            } else {
                None
            }
        });
    let selected = current
        .as_deref()
        .and_then(|current| {
            options.iter().position(|choice| {
                choice.value.eq_ignore_ascii_case(current)
                    || choice.name.eq_ignore_ascii_case(current)
            })
        })
        .unwrap_or(0);
    state.overlay = Some(Overlay::EffortPicker {
        tier,
        harness_id,
        model_id,
        options,
        selected,
        scroll: 0,
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn apply_tier_effort(
    active: Option<&mut ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    tier: Tier,
    harness_id: &str,
    model_id: Option<&str>,
    level: &str,
) {
    let mut live_note = None::<String>;
    if tier == Tier::Lead
        && let Some(live) = active
        && let Err(error) = live.live.set_thought_level(level.to_owned()).await
    {
        live_note = Some(format!("live apply failed: {error}"));
    }
    let Some(model_id) = model_id.map(str::to_owned) else {
        state.set_toast(
            format!("Select a {} model before setting effort.", tier.label()),
            ToastKind::Info,
        );
        return;
    };
    match store
        .set_tier_model_effort(tier, harness_id, &model_id, level)
        .await
    {
        Ok(()) => {
            if let Some(snapshot) = state.cached_setup.as_mut() {
                let key = (tier, harness_id.to_owned());
                let entry = snapshot.tier_preferences.entry(key).or_insert_with(|| {
                    acpc_core::local_events::TierPreferenceValues {
                        model_id: Some(model_id.clone()),
                        effort: None,
                        revision: 0,
                    }
                });
                entry.model_id = Some(model_id.clone());
                entry.effort = Some(level.to_owned());
            }
            let scope = if tier == Tier::Lead && live_note.is_none() {
                ""
            } else {
                " (saved for next launch)"
            };
            let toast = match live_note {
                Some(note) => format!("{} effort {level}{scope}; {note}", tier.label()),
                None => format!("{} effort: {level}{scope}", tier.label()),
            };
            state.set_toast(toast, ToastKind::Success);
        }
        Err(error) => {
            state.set_toast(format!("Effort save failed: {error}"), ToastKind::Error);
        }
    }
}
