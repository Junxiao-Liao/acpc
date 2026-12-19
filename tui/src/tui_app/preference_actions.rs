use acpc_core::LocalEventStore;
use acpc_protocol::approval_mode::{ApprovalPolicy, classify_mode_id, match_requested_mode};
use acpc_protocol::orchestration::Tier;

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{Overlay, TierTargetRow};
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{ThemeId, set_active_theme};

pub fn effective_mode_id(state: &TuiState) -> String {
    if !state.approval_mode.trim().is_empty() {
        return state.approval_mode.clone();
    }
    state
        .controls
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "manual".to_owned())
}

pub fn effective_mode_badge(state: &TuiState) -> (String, ApprovalPolicy) {
    let mode_id = effective_mode_id(state);
    let (choices, _) = state.controls.effective_mode_choices();
    let label = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(&mode_id))
        .map(|choice| choice.name.clone())
        .unwrap_or_else(|| mode_id.clone());
    (label, classify_mode_id(&mode_id))
}

pub fn open_mode_picker(state: &mut TuiState) {
    let (modes, native) = state.controls.effective_mode_choices();
    let current = effective_mode_id(state);
    let selected = modes
        .iter()
        .position(|choice| choice.value.eq_ignore_ascii_case(&current))
        .unwrap_or(0);
    state.overlay = Some(Overlay::ModePicker {
        modes,
        native,
        selected,
        scroll: 0,
    });
}

pub fn tier_harness(state: &TuiState, tier: Tier) -> Option<String> {
    match tier {
        Tier::Lead => {
            if state.harness.trim().is_empty() {
                None
            } else {
                Some(state.harness.clone())
            }
        }
        Tier::Middle => state
            .orchestration
            .as_ref()
            .and_then(|orchestration| orchestration.middle.clone()),
        Tier::Worker => state
            .orchestration
            .as_ref()
            .map(|orchestration| orchestration.worker.clone()),
    }
}

pub fn tier_effort_options(
    state: &TuiState,
    tier: Tier,
    harness_id: &str,
) -> Vec<acpc_protocol::capabilities::SessionConfigChoice> {
    let model_id = if tier == Tier::Lead {
        state.controls.current_model.clone()
    } else {
        None
    }
    .or_else(|| {
        state.cached_setup.as_ref().and_then(|snapshot| {
            snapshot
                .tier_preferences
                .get(&(tier, harness_id.to_owned()))
                .and_then(|preference| preference.model_id.clone())
        })
    });
    if let Some(model_id) = model_id.as_deref()
        && let Some(options) = state
            .cached_setup
            .as_ref()
            .and_then(|snapshot| snapshot.harness_model_effort_options.get(harness_id))
            .and_then(|by_model| by_model.get(model_id))
    {
        return options.clone();
    }
    if tier == Tier::Lead
        && let Some(options) = state
            .controls
            .thought_level_option()
            .and_then(|option| option.select_options().map(<[_]>::to_vec))
        && !options.is_empty()
    {
        return options;
    }
    state
        .cached_setup
        .as_ref()
        .and_then(|snapshot| snapshot.harness_effort_options.get(harness_id))
        .cloned()
        .unwrap_or_default()
}

pub fn tier_target_rows(state: &TuiState) -> Vec<TierTargetRow> {
    let preference = |tier: Tier, harness: &str| {
        state
            .cached_setup
            .as_ref()
            .and_then(|snapshot| snapshot.tier_preferences.get(&(tier, harness.to_owned())))
            .map(|values| (values.model_id.clone(), values.effort.clone()))
    };
    let mut rows = Vec::new();
    let lead_harness = state.harness.clone();
    let (pref_model, pref_effort) = preference(Tier::Lead, &lead_harness).unwrap_or((None, None));
    rows.push(TierTargetRow {
        tier: Tier::Lead,
        harness_id: lead_harness,
        model_id: state.controls.current_model.clone().or(pref_model),
        effort: state
            .controls
            .thought_level_option()
            .and_then(|option| option.current_value_str().map(str::to_owned))
            .or(pref_effort),
    });
    if let Some(orchestration) = state.orchestration.as_ref() {
        if let Some(middle) = orchestration.middle.as_deref() {
            let (model, effort) = preference(Tier::Middle, middle).unwrap_or((None, None));
            rows.push(TierTargetRow {
                tier: Tier::Middle,
                harness_id: middle.to_owned(),
                model_id: model.or_else(|| orchestration.middle_model.clone()),
                effort,
            });
        }
        let worker = orchestration.worker.clone();
        let (model, effort) = preference(Tier::Worker, &worker).unwrap_or((None, None));
        rows.push(TierTargetRow {
            tier: Tier::Worker,
            harness_id: worker,
            model_id: model.or_else(|| orchestration.worker_model.clone()),
            effort,
        });
    }
    rows
}

pub fn open_tier_or_model_picker(state: &mut TuiState, query: String) -> UiAction {
    let rows = tier_target_rows(state);
    if rows.len() > 1 {
        state.overlay = Some(Overlay::TierPicker {
            command: crate::tui_app::overlay_state::TierCommand::Model { query },
            rows,
            selected: 0,
            scroll: 0,
        });
        UiAction::None
    } else {
        UiAction::OpenModelPicker(query)
    }
}

pub fn open_tier_or_effort_picker(state: &mut TuiState, level: Option<String>) -> UiAction {
    let rows = tier_target_rows(state);
    if rows.len() > 1 {
        state.overlay = Some(Overlay::TierPicker {
            command: crate::tui_app::overlay_state::TierCommand::Effort { level },
            rows,
            selected: 0,
            scroll: 0,
        });
        UiAction::None
    } else {
        UiAction::OpenTierEffortPicker {
            tier: Tier::Lead,
            typed: level.filter(|level| !level.is_empty()),
        }
    }
}

pub async fn apply_mode(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    requested: Option<&str>,
) {
    let (choices, native) = state.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let current = effective_mode_id(state);
    let (applied_target, skipped) = if let Some(requested) = requested {
        let target = match match_requested_mode(requested, &choices) {
            Some(matched) => matched.to_owned(),
            None => {
                let valid = choices
                    .iter()
                    .map(|choice| choice.value.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                state.set_toast(
                    format!("Unknown mode '{requested}'. Use: {valid}"),
                    ToastKind::Error,
                );
                return;
            }
        };
        if let Some(live) = active {
            match live.live.set_mode(target.clone()).await {
                Ok(()) => {
                    state.controls = live.live.controls().await;
                    let actual = live.live.active_mode().await.unwrap_or(target);
                    state.approval_mode = actual.clone();
                    (actual, Vec::new())
                }
                Err(error) => {
                    state.set_toast(format!("Mode change failed: {error}"), ToastKind::Error);
                    return;
                }
            }
        } else {
            state.approval_mode = target.clone();
            (target, Vec::new())
        }
    } else {
        let current_idx = choices
            .iter()
            .position(|choice| choice.value.eq_ignore_ascii_case(&current))
            .unwrap_or(0);
        if let Some(live) = active {
            let idle = live.live.is_idle().await;
            let mut skipped = Vec::new();
            let mut last_error = None::<String>;
            let mut applied = None::<String>;
            for step in 1..choices.len() {
                let candidate = &choices[(current_idx + step) % choices.len()];
                match live.live.set_mode(candidate.value.clone()).await {
                    Ok(()) => {
                        state.controls = live.live.controls().await;
                        let actual = live
                            .live
                            .active_mode()
                            .await
                            .unwrap_or_else(|| candidate.value.clone());
                        if idle && actual.eq_ignore_ascii_case(&current) {
                            skipped.push(candidate.name.clone());
                            continue;
                        }
                        state.approval_mode = actual.clone();
                        applied = Some(actual);
                        break;
                    }
                    Err(error) => {
                        last_error = Some(error.to_string());
                        skipped.push(candidate.name.clone());
                    }
                }
            }
            let Some(actual) = applied else {
                let msg = match last_error {
                    Some(error) => format!("Mode change failed: {error}"),
                    None => "No other mode is available for this model.".to_owned(),
                };
                state.set_toast(msg, ToastKind::Error);
                return;
            };
            (actual, skipped)
        } else {
            let target = choices[(current_idx + 1) % choices.len()].value.clone();
            state.approval_mode = target.clone();
            (target, Vec::new())
        }
    };
    let display = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(&applied_target))
        .map(|choice| choice.name.clone())
        .unwrap_or_else(|| applied_target.clone());
    if let Ok(mut settings) = store.load_settings().await {
        settings.approval_mode = applied_target.clone();
        let _ = store.save_settings(&settings).await;
        if let Some(snapshot) = state.cached_setup.as_mut() {
            snapshot.settings.approval_mode = applied_target.clone();
        }
    }
    let suffix = if native { "" } else { " (client)" };
    let note = if skipped.is_empty() {
        format!("Mode: {display}{suffix}")
    } else {
        format!("Mode: {display}{suffix} (skipped {})", skipped.join(", "))
    };
    state.set_toast(note, ToastKind::Success);
}

pub async fn apply_set_theme(store: &LocalEventStore, state: &mut TuiState, theme: ThemeId) {
    match store.load_settings().await {
        Ok(mut settings) => {
            settings.theme = theme.as_str().to_owned();
            match store.save_settings(&settings).await {
                Ok(()) => {
                    set_active_theme(theme);
                    if let Some(snapshot) = state.cached_setup.as_mut() {
                        snapshot.settings.theme = settings.theme.clone();
                    }
                    state.set_toast(format!("Theme: {}", theme.as_str()), ToastKind::Success);
                }
                Err(error) => {
                    state.set_toast(format!("Theme save failed: {error}"), ToastKind::Error);
                }
            }
        }
        Err(error) => {
            state.set_toast(
                format!("Theme settings load failed: {error}"),
                ToastKind::Error,
            );
        }
    }
}
