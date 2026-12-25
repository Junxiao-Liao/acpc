use acpc_core::LocalEventStore;
use acpc_protocol::approval_mode::{ApprovalPolicy, client_mode_choices, match_requested_mode};
use acpc_protocol::capabilities::SessionConfigChoice;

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
        .into_iter()
        .chain(client_mode_choices())
        .find(|choice| choice.value.eq_ignore_ascii_case(&mode_id))
        .map_or_else(|| mode_id.clone(), |choice| choice.name);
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

pub(crate) async fn set_mode(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
    requested: String,
) {
    let (choices, native) = state.session.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let Some(target) = match_requested_mode(&requested, &choices).map(str::to_owned) else {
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
    };
    let applied = match active {
        Some(live) => match switch_live_mode(live, state, &target).await {
            Ok(actual) => actual,
            Err(error) => {
                state.set_toast(
                    t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
                    ToastKind::Error,
                );
                return;
            }
        },
        None => target,
    };
    state.session.approval_mode = applied.clone();
    save_applied_mode(store, state, &applied).await;
    announce_applied_mode(state, &choices, native, &applied, &[]);
}

pub(crate) async fn cycle_mode(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    let (choices, native) = state.session.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let in_force = match active {
        Some(live) => live.live.active_mode().await,
        None => None,
    };
    let current = in_force.unwrap_or_else(|| effective_mode_id(state));
    let following = choices_after_current(&choices, &current);
    let (applied, skipped) = match active {
        Some(live) => match cycle_live_mode(live, state, &following, &current).await {
            Ok(cycled) => cycled,
            Err(message) => {
                state.set_toast(message, ToastKind::Error);
                return;
            }
        },
        None => {
            let Some(next) = following.first().copied().or_else(|| choices.first()) else {
                return;
            };
            (next.value.clone(), Vec::new())
        }
    };
    state.session.approval_mode = applied.clone();
    save_applied_mode(store, state, &applied).await;
    announce_applied_mode(state, &choices, native, &applied, &skipped);
}

fn choices_after_current<'a>(
    choices: &'a [SessionConfigChoice],
    current: &str,
) -> Vec<&'a SessionConfigChoice> {
    let current_index = choices
        .iter()
        .position(|choice| choice.value.eq_ignore_ascii_case(current))
        .unwrap_or(0);
    choices
        .iter()
        .cycle()
        .skip(current_index + 1)
        .take(choices.len().saturating_sub(1))
        .collect()
}

async fn switch_live_mode(
    live: &ActiveSession,
    state: &mut TuiState,
    target: &str,
) -> anyhow::Result<String> {
    live.live.set_mode(target.to_owned()).await?;
    state.session.controls = live.live.controls().await;
    Ok(live
        .live
        .active_mode()
        .await
        .unwrap_or_else(|| target.to_owned()))
}

async fn cycle_live_mode(
    live: &ActiveSession,
    state: &mut TuiState,
    candidates: &[&SessionConfigChoice],
    current: &str,
) -> Result<(String, Vec<String>), String> {
    let idle = live.live.is_idle().await;
    let mut skipped = Vec::new();
    let mut last_error = None;
    for candidate in candidates {
        match switch_live_mode(live, state, &candidate.value).await {
            Ok(actual) if idle && actual.eq_ignore_ascii_case(current) => {}
            Ok(actual) => return Ok((actual, skipped)),
            Err(error) => last_error = Some(error),
        }
        skipped.push(candidate.name.clone());
    }
    Err(match last_error {
        Some(error) => t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
        None => t!(app::NO_OTHER_MODE).into_owned(),
    })
}

async fn save_applied_mode(store: &LocalEventStore, state: &mut TuiState, applied: &str) {
    if let Ok(mut settings) = store.load_settings().await {
        settings.approval_mode = applied.to_owned();
        let _ = store.save_settings(&settings).await;
        if let Some(snapshot) = state.session.cached_setup.as_mut() {
            snapshot.settings.approval_mode = applied.to_owned();
        }
    }
}

fn announce_applied_mode(
    state: &mut TuiState,
    choices: &[SessionConfigChoice],
    native: bool,
    applied: &str,
    skipped: &[String],
) {
    let display = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(applied))
        .map_or(applied, |choice| choice.name.as_str());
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
