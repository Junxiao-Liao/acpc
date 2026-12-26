use std::path::PathBuf;
use std::sync::Arc;

use acpc_protocol::capabilities::{SessionConfigOption, SessionControls};
use acpc_protocol::events::{Event, NextTurnSettings};

use crate::registry::Registry;

#[derive(Clone)]
pub(super) struct HarnessChange {
    pub registry: Arc<Registry>,
    pub cwd: PathBuf,
    pub target: String,
}

pub(super) enum WaitingChange {
    Harness(HarnessChange),
    Model(String),
    ThoughtLevel(String),
}

pub(super) struct SettingsInEffect<'a> {
    pub harness_id: &'a str,
    pub controls: &'a SessionControls,
}

#[derive(Default)]
pub(crate) struct WaitingChanges {
    pub(super) harness: Option<HarnessChange>,
    pub(super) model_id: Option<String>,
    pub(super) thought_level: Option<String>,
}

impl WaitingChanges {
    pub(super) fn is_empty(&self) -> bool {
        self.harness.is_none() && self.model_id.is_none() && self.thought_level.is_none()
    }

    pub(super) fn add(&mut self, change: WaitingChange, now: &SettingsInEffect<'_>) {
        match change {
            WaitingChange::Harness(change) => {
                let is_new = change.target != now.harness_id;
                *self = Self {
                    harness: is_new.then_some(change),
                    ..Self::default()
                };
            }
            WaitingChange::Model(model_id) => {
                let stays = self.harness.is_none()
                    && now.controls.current_model.as_deref() == Some(model_id.as_str());
                self.model_id = (!stays).then_some(model_id);
                self.thought_level = None;
            }
            WaitingChange::ThoughtLevel(level) => {
                let stays = self.harness.is_none()
                    && self.model_id.is_none()
                    && thought_level(now.controls) == Some(level.as_str());
                self.thought_level = (!stays).then_some(level);
            }
        }
    }

    pub(super) fn event(&self) -> Event {
        let update = self.settings().to_update();
        Event::AgentUpdate { update }
    }

    pub(super) fn settings(&self) -> NextTurnSettings {
        NextTurnSettings {
            harness_id: self.harness.as_ref().map(|change| change.target.clone()),
            model_id: self.model_id.clone(),
            thought_level: self.thought_level.clone(),
        }
    }
}

pub(super) fn thought_level(controls: &SessionControls) -> Option<&str> {
    controls
        .thought_level_option()
        .and_then(SessionConfigOption::current_value_str)
}
