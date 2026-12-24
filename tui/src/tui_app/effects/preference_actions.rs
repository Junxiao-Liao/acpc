use acpc_core::LocalEventStore;
use acpc_protocol::approval_mode::{ApprovalPolicy, match_requested_mode};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::ActiveSession;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::theme::{ThemeId, set_active_theme};

pub(crate) fn effective_mode_id(state: &TuiState) -> String {
    if !state.session.approval_mode.trim().is_empty() {
        return state.session.approval_mode.clone();
    }
    state
        .session
        .controls
        .mode_option()
        .and_then(|option| option.current_value_str().map(str::to_owned))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "manual".to_owned())
}

pub(crate) fn effective_mode_badge(state: &TuiState) -> (String, ApprovalPolicy) {
    let mode_id = effective_mode_id(state);
    let (choices, _) = state.session.controls.effective_mode_choices();
    let label = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(&mode_id))
        .map_or_else(|| mode_id.clone(), |choice| choice.name.clone());
    (label, state.session.controls.classify_mode(&mode_id))
}

pub(crate) fn open_mode_picker(state: &mut TuiState) {
    let (modes, native) = state.session.controls.effective_mode_choices();
    let current = effective_mode_id(state);
    let selected = modes
        .iter()
        .position(|choice| choice.value.eq_ignore_ascii_case(&current))
        .unwrap_or(0);
    state.overlay.overlay = Some(Overlay::ModePicker {
        modes,
        native,
        selected,
        scroll: 0,
    });
}

pub(crate) async fn apply_mode(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    requested: Option<&str>,
) {
    let (choices, native) = state.session.controls.effective_mode_choices();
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
                    t!(app::UNKNOWN_MODE, requested = requested, valid = valid).into_owned(),
                    ToastKind::Error,
                );
                return;
            }
        };
        if let Some(live) = active {
            match live.live.set_mode(target.clone()).await {
                Ok(()) => {
                    state.session.controls = live.live.controls().await;
                    let actual = live.live.active_mode().await.unwrap_or(target);
                    state.session.approval_mode = actual.clone();
                    (actual, Vec::new())
                }
                Err(error) => {
                    state.set_toast(
                        t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
                        ToastKind::Error,
                    );
                    return;
                }
            }
        } else {
            state.session.approval_mode = target.clone();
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
                        state.session.controls = live.live.controls().await;
                        let actual = live
                            .live
                            .active_mode()
                            .await
                            .unwrap_or_else(|| candidate.value.clone());
                        if idle && actual.eq_ignore_ascii_case(&current) {
                            skipped.push(candidate.name.clone());
                            continue;
                        }
                        state.session.approval_mode = actual.clone();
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
                    Some(error) => t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
                    None => t!(app::NO_OTHER_MODE).into_owned(),
                };
                state.set_toast(msg, ToastKind::Error);
                return;
            };
            (actual, skipped)
        } else {
            let target = choices[(current_idx + 1) % choices.len()].value.clone();
            state.session.approval_mode = target.clone();
            (target, Vec::new())
        }
    };
    let display = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(&applied_target))
        .map_or_else(|| applied_target.clone(), |choice| choice.name.clone());
    if let Ok(mut settings) = store.load_settings().await {
        settings.approval_mode = applied_target.clone();
        let _ = store.save_settings(&settings).await;
        if let Some(snapshot) = state.session.cached_setup.as_mut() {
            snapshot.settings.approval_mode = applied_target.clone();
        }
    }
    let suffix = if native {
        "".into()
    } else {
        t!(app::MODE_CLIENT_SUFFIX)
    };
    let note = if skipped.is_empty() {
        t!(app::MODE_TOAST, display = display, suffix = suffix).into_owned()
    } else {
        t!(
            app::MODE_TOAST_SKIPPED,
            display = display,
            suffix = suffix,
            skipped = skipped.join(", ")
        )
        .into_owned()
    };
    state.set_toast(note, ToastKind::Success);
}

pub(crate) async fn apply_set_theme(store: &LocalEventStore, state: &mut TuiState, theme: ThemeId) {
    match store.load_settings().await {
        Ok(mut settings) => {
            settings.theme = theme.as_str().to_owned();
            match store.save_settings(&settings).await {
                Ok(()) => {
                    set_active_theme(theme);
                    if let Some(snapshot) = state.session.cached_setup.as_mut() {
                        snapshot.settings.theme = settings.theme.clone();
                    }
                    state.set_toast(
                        t!(app::THEME_TOAST, theme = theme.as_str()).into_owned(),
                        ToastKind::Success,
                    );
                }
                Err(error) => {
                    state.set_toast(
                        t!(app::THEME_SAVE_FAILED, error = error).into_owned(),
                        ToastKind::Error,
                    );
                }
            }
        }
        Err(error) => {
            state.set_toast(
                t!(app::THEME_SETTINGS_LOAD_FAILED, error = error).into_owned(),
                ToastKind::Error,
            );
        }
    }
}
