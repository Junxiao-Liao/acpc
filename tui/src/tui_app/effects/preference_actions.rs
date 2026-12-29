use acpc_core::LocalEventStore;
use acpc_protocol::approval_mode::{ApprovalPolicy, client_mode_choices, match_requested_mode};
use acpc_protocol::capabilities::SessionConfigChoice;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::spinner_frame;
use crate::tui_app::session_ops::mode_change::{
    ModeChange, ModeRequest, request_mode, save_mode, show_saved_mode,
};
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
    let now = mode_label(state, &mode_id);
    let next = match (&state.session.mode_change, &state.session.next_mode) {
        (Some(change), _) => Some(format!(
            "{} {}",
            spinner_frame(state),
            mode_label(state, change.wanted())
        )),
        (None, next) => next.as_ref().map(|next| mode_label(state, next)),
    };
    let label = match next {
        Some(next) => t!(app::MODE_THEN_NEXT, now = now, next = next).into_owned(),
        None => now,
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

pub(crate) async fn set_mode(ctx: &mut IdleActionContext<'_>, requested: String) {
    let (choices, _) = ctx.state.session.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let Some(target) = match_requested_mode(&requested, &choices).map(str::to_owned) else {
        let valid = choices
            .iter()
            .map(|choice| choice.value.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        ctx.state.set_toast(
            t!(app::UNKNOWN_MODE, requested = requested, valid = valid).into_owned(),
            ToastKind::Error,
        );
        return;
    };
    match ctx.active.as_ref() {
        Some(live) => {
            let request = ModeRequest::Exactly(target);
            request_mode(live, ctx.store, ctx.state, request, ctx.sess_tx);
        }
        None => enter_mode_of_next_session(ctx.store, ctx.state, target).await,
    }
}

pub(crate) async fn cycle_mode(ctx: &mut IdleActionContext<'_>) {
    let (choices, _) = ctx.state.session.controls.effective_mode_choices();
    if choices.is_empty() {
        return;
    }
    let wanted = ctx
        .state
        .session
        .mode_change
        .as_ref()
        .map(ModeChange::wanted);
    let current = match (wanted, ctx.active.as_ref()) {
        (Some(wanted), _) => Some(wanted.to_owned()),
        (None, Some(live)) => live.live.active_mode().await,
        (None, None) => None,
    };
    let current = current.unwrap_or_else(|| effective_mode_id(ctx.state));
    let following = modes_after(&choices, &current);
    match ctx.active.as_ref() {
        Some(live) => {
            let request = ModeRequest::FirstThatWorks(following);
            request_mode(live, ctx.store, ctx.state, request, ctx.sess_tx);
        }
        None => {
            let next = following.into_iter().next();
            let next = next.or_else(|| choices.first().map(|choice| choice.value.clone()));
            if let Some(next) = next {
                enter_mode_of_next_session(ctx.store, ctx.state, next).await;
            }
        }
    }
}

fn modes_after(choices: &[SessionConfigChoice], current: &str) -> Vec<String> {
    let current_index = choices
        .iter()
        .position(|choice| choice.value.eq_ignore_ascii_case(current))
        .unwrap_or(0);
    choices
        .iter()
        .cycle()
        .skip(current_index + 1)
        .take(choices.len().saturating_sub(1))
        .map(|choice| choice.value.clone())
        .collect()
}

async fn enter_mode_of_next_session(store: &LocalEventStore, state: &mut TuiState, mode: String) {
    let saved = save_mode(store, &mode).await;
    show_saved_mode(state, saved.map_err(|error| error.to_string()));
    state.session.enter_mode(mode);
}

pub(crate) async fn apply_set_theme(store: &LocalEventStore, state: &mut TuiState, theme: ThemeId) {
    set_active_theme(theme);
    let saved = store
        .update_settings(move |settings| {
            theme.as_str().clone_into(&mut settings.theme);
            Ok(())
        })
        .await;
    match saved {
        Ok(settings) => {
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
