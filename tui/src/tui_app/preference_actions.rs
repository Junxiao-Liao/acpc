use acpc_core::LocalEventStore;
use acpc_protocol::approval_mode::{ApprovalPolicy, classify_mode_id, match_requested_mode};

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{ThemeId, set_active_theme};

pub fn effective_mode_id(state: &TuiState) -> String {
    if state.active_turn.is_some() && !state.approval_mode.trim().is_empty() {
        return state.approval_mode.clone();
    }
    state
        .controls
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .filter(|value| !value.is_empty())
        .or_else(|| (!state.approval_mode.trim().is_empty()).then(|| state.approval_mode.clone()))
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

pub async fn apply_thought_level(
    active: Option<&ActiveSession>,
    state: &mut TuiState,
    requested: Option<&str>,
    cycle_delta: i8,
) {
    let Some(live) = active else {
        state.set_toast("No active session for effort control.", ToastKind::Info);
        return;
    };
    let controls = live.live.controls().await;
    let Some(option) = controls.thought_level_option() else {
        state.set_toast(
            "This harness does not advertise effort levels.",
            ToastKind::Info,
        );
        return;
    };
    let Some(choices) = option.select_options() else {
        state.set_toast(
            "This harness does not advertise selectable effort levels.",
            ToastKind::Info,
        );
        return;
    };
    if choices.is_empty() {
        state.set_toast("No effort levels are advertised.", ToastKind::Info);
        return;
    }
    let selected = if let Some(requested) = requested {
        let requested = requested.trim();
        match choices
            .iter()
            .find(|choice| {
                choice.value.eq_ignore_ascii_case(requested)
                    || choice.name.eq_ignore_ascii_case(requested)
            })
            .map(|choice| choice.value.clone())
        {
            Some(value) => value,
            None => {
                let valid = choices
                    .iter()
                    .map(|choice| choice.value.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                state.set_toast(
                    format!("Unknown effort '{requested}'. Use one of: {valid}"),
                    ToastKind::Error,
                );
                return;
            }
        }
    } else {
        let current = option.current_value_str().unwrap_or("");
        let current_index = choices
            .iter()
            .position(|choice| {
                choice.value.eq_ignore_ascii_case(current)
                    || choice.name.eq_ignore_ascii_case(current)
            })
            .unwrap_or(0) as isize;
        let len = choices.len() as isize;
        let next = (current_index + cycle_delta as isize).clamp(0, len - 1) as usize;
        choices[next].value.clone()
    };
    match live.live.set_thought_level(selected.clone()).await {
        Ok(()) => {
            state.controls = live.live.controls().await;
            state.set_toast(format!("Effort: {selected}"), ToastKind::Success);
        }
        Err(error) => {
            state.set_toast(format!("Effort change failed: {error}"), ToastKind::Error);
        }
    }
}
