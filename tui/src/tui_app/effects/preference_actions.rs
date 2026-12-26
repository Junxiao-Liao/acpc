use acpc_core::{LocalEventStore, SettingChange};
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
    let label = match &state.session.next_mode {
        Some(next) => t!(
            app::MODE_AFTER_THIS_TURN,
            now = mode_label(state, &mode_id),
            next = mode_label(state, next)
        )
        .into_owned(),
        None => mode_label(state, &mode_id),
    };
    (label, state.session.controls.classify_mode(&mode_id))
}

fn mode_label(state: &TuiState, mode_id: &str) -> String {
    let (choices, _) = state.session.controls.effective_mode_choices();
    choices
        .into_iter()
        .chain(client_mode_choices())
        .find(|choice| choice.value.eq_ignore_ascii_case(mode_id))
        .map(|choice| choice.name)
        .or_else(|| ApprovalPolicy::parse(mode_id).map(|policy| policy.label().to_owned()))
        .unwrap_or_else(|| mode_id.to_owned())
}

pub(crate) fn open_mode_picker(state: &mut TuiState) {
    let (modes, _) = state.session.controls.effective_mode_choices();
    let current = effective_mode_id(state);
    let selected = modes
        .iter()
        .position(|choice| choice.value.eq_ignore_ascii_case(&current))
        .unwrap_or(0);
    state.overlay.overlay = Some(Overlay::ModePicker {
        modes,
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
    let (choices, _) = state.session.controls.effective_mode_choices();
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
            Ok(changed) => changed,
            Err(error) => {
                state.set_toast(
                    t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
                    ToastKind::Error,
                );
                return;
            }
        },
        None => ChangedMode::in_effect(target),
    };
    show_and_save_mode(store, state, applied).await;
}

pub(crate) async fn cycle_mode(
    active: Option<&ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    let (choices, _) = state.session.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let in_force = match active {
        Some(live) => live.live.active_mode().await,
        None => None,
    };
    let current = in_force.unwrap_or_else(|| effective_mode_id(state));
    let following = choices_after_current(&choices, &current);
    let applied = match active {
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
            ChangedMode::in_effect(next.value.clone())
        }
    };
    show_and_save_mode(store, state, applied).await;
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
) -> anyhow::Result<ChangedMode> {
    let change = live.live.set_mode(target.to_owned()).await?;
    state.session.controls = live.live.controls().await;
    let mode_id = live.live.active_mode().await;
    Ok(ChangedMode::new(
        mode_id.unwrap_or_else(|| target.to_owned()),
        change,
    ))
}

async fn cycle_live_mode(
    live: &ActiveSession,
    state: &mut TuiState,
    candidates: &[&SessionConfigChoice],
    current: &str,
) -> Result<ChangedMode, String> {
    let mut last_error = None;
    for candidate in candidates {
        match switch_live_mode(live, state, &candidate.value).await {
            Ok(changed) if changed.mode_id.eq_ignore_ascii_case(current) => {}
            Ok(changed) => return Ok(changed),
            Err(error) => last_error = Some(error),
        }
    }
    Err(match last_error {
        Some(error) => t!(app::MODE_CHANGE_FAILED, error = error).into_owned(),
        None => t!(app::NO_OTHER_MODE).into_owned(),
    })
}

pub(crate) struct ChangedMode {
    mode_id: String,
    change: SettingChange,
}

impl ChangedMode {
    pub(crate) fn new(mode_id: String, change: SettingChange) -> Self {
        Self { mode_id, change }
    }

    fn in_effect(mode_id: String) -> Self {
        Self::new(mode_id, SettingChange::InEffect)
    }

    pub(crate) fn show(self, state: &mut TuiState) {
        match self.change {
            SettingChange::InEffect => state.session.enter_mode(self.mode_id),
            SettingChange::AfterThisTurn => state.session.next_mode = Some(self.mode_id),
        }
    }
}

async fn show_and_save_mode(store: &LocalEventStore, state: &mut TuiState, changed: ChangedMode) {
    save_applied_mode(store, state, &changed.mode_id).await;
    changed.show(state);
}

async fn save_applied_mode(store: &LocalEventStore, state: &mut TuiState, applied: &str) {
    let approval_mode = applied.to_owned();
    let saved = store
        .update_settings(|settings| {
            settings.approval_mode = approval_mode;
            Ok(())
        })
        .await;
    match saved {
        Ok(settings) => {
            if let Some(snapshot) = state.session.cached_setup.as_mut() {
                snapshot.settings = settings;
            }
        }
        Err(error) => state.set_toast(
            t!(app::MODE_SAVE_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

pub(crate) async fn apply_set_theme(store: &LocalEventStore, state: &mut TuiState, theme: ThemeId) {
    let saved = store
        .update_settings(move |settings| {
            theme.as_str().clone_into(&mut settings.theme);
            Ok(())
        })
        .await;
    match saved {
        Ok(settings) => {
            set_active_theme(theme);
            if let Some(snapshot) = state.session.cached_setup.as_mut() {
                snapshot.settings.theme = settings.theme;
            }
            state.set_toast(
                t!(app::THEME_TOAST, theme = theme.as_str()).into_owned(),
                ToastKind::Success,
            );
        }
        Err(error) => state.set_toast(
            t!(app::THEME_SAVE_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}
