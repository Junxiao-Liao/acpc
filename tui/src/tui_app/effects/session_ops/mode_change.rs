use acpc_core::{LiveSession, LocalEventStore, LocalSettings, SettingChange};
use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;
use tokio::sync::mpsc;

use super::{ActiveSession, SessionBgResult};
use crate::strings::app;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) enum ModeRequest {
    Exactly(String),
    FirstThatWorks(Vec<String>),
}

impl ModeRequest {
    fn wanted(&self) -> Option<&String> {
        match self {
            Self::Exactly(mode) => Some(mode),
            Self::FirstThatWorks(modes) => modes.first(),
        }
    }
}

pub(crate) struct ModeChange {
    running: String,
    next: Option<ModeRequest>,
}

impl ModeChange {
    pub(crate) fn wanted(&self) -> &str {
        let next = self.next.as_ref().and_then(ModeRequest::wanted);
        next.unwrap_or(&self.running)
    }
}

pub(crate) struct ChangedMode {
    mode_id: String,
    change: SettingChange,
}

impl ChangedMode {
    pub(crate) fn new(mode_id: String, change: SettingChange) -> Self {
        Self { mode_id, change }
    }

    pub(crate) fn show(self, state: &mut TuiState) {
        match self.change {
            SettingChange::InEffect => state.session.enter_mode(self.mode_id),
            SettingChange::AfterThisTurn => state.session.next_mode = Some(self.mode_id),
        }
    }
}

pub(crate) struct ModeOutcome {
    controls: SessionControls,
    changed: Result<(ChangedMode, Result<LocalSettings, String>), String>,
}

pub(crate) fn request_mode(
    active: &ActiveSession,
    store: &LocalEventStore,
    state: &mut TuiState,
    request: ModeRequest,
    results: &mpsc::UnboundedSender<SessionBgResult>,
) {
    if let Some(change) = state.session.mode_change.as_mut() {
        change.next = Some(request);
        return;
    }
    let Some(running) = request.wanted().cloned() else {
        return state.set_toast(t!(app::NO_OTHER_MODE).into_owned(), ToastKind::Error);
    };
    state.session.mode_change = Some(ModeChange {
        running,
        next: None,
    });
    let (live, store, results) = (active.live.clone(), store.clone(), results.clone());
    let session = active.logical_session_id;
    tokio::spawn(async move {
        let changed = match change_mode(&live, request).await {
            Ok(changed) => {
                let saved = save_mode(&store, &changed.mode_id).await;
                Ok((changed, saved.map_err(|error| error.to_string())))
            }
            Err(message) => Err(message),
        };
        let outcome = Box::new(ModeOutcome {
            controls: live.controls().await,
            changed,
        });
        let _ = results.send(SessionBgResult::ModeChanged { session, outcome });
    });
}

async fn change_mode(live: &LiveSession, request: ModeRequest) -> Result<ChangedMode, String> {
    let failed = |error| t!(app::MODE_CHANGE_FAILED, error = error).into_owned();
    let modes = match request {
        ModeRequest::Exactly(mode) => return set_mode(live, mode).await.map_err(failed),
        ModeRequest::FirstThatWorks(modes) => modes,
    };
    let before = live.active_mode().await;
    let mut last_error = None;
    for mode in modes {
        match set_mode(live, mode).await {
            Ok(changed) if is_same_mode(before.as_ref(), &changed.mode_id) => {}
            Ok(changed) => return Ok(changed),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.map_or_else(|| t!(app::NO_OTHER_MODE).into_owned(), failed))
}

async fn set_mode(live: &LiveSession, mode: String) -> anyhow::Result<ChangedMode> {
    let change = live.set_mode(mode.clone()).await?;
    let in_force = live.active_mode().await;
    Ok(ChangedMode::new(in_force.unwrap_or(mode), change))
}

fn is_same_mode(before: Option<&String>, now: &str) -> bool {
    before.is_some_and(|before| before.eq_ignore_ascii_case(now))
}

pub(crate) async fn save_mode(
    store: &LocalEventStore,
    mode_id: &str,
) -> anyhow::Result<LocalSettings> {
    let approval_mode = mode_id.to_owned();
    store
        .update_settings(|settings| {
            settings.approval_mode = approval_mode;
            Ok(())
        })
        .await
}

pub(crate) fn show_mode_outcome(
    active: &ActiveSession,
    store: &LocalEventStore,
    state: &mut TuiState,
    outcome: ModeOutcome,
    results: &mpsc::UnboundedSender<SessionBgResult>,
) {
    let next = state
        .session
        .mode_change
        .take()
        .and_then(|change| change.next);
    state.session.controls = outcome.controls;
    match outcome.changed {
        Ok((changed, saved)) => {
            changed.show(state);
            show_saved_mode(state, saved);
        }
        Err(message) => state.set_toast(message, ToastKind::Error),
    }
    if let Some(next) = next {
        request_mode(active, store, state, next, results);
    }
}

pub(crate) fn show_saved_mode(state: &mut TuiState, saved: Result<LocalSettings, String>) {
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
