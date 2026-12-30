use std::collections::BTreeMap;

use acpc_core::{FusionProfile, Harness, LocalSettings, RegistryAgentCandidate};
use acpc_protocol::capabilities::{HarnessLoginStatus, SessionConfigChoice, SessionModel};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::{HarnessForm, RunnerConsent};
use crate::tui_app::text_input::TextInput;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ConnectPane {
    Configured,
    Registry,
}

#[derive(Clone)]
pub(crate) struct ConnectScreen {
    pub first_run: bool,
    pub loading: bool,
    pub configured: Vec<(String, Harness)>,
    pub settings: LocalSettings,
    pub profiles: Vec<FusionProfile>,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_model_effort_options: BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    pub harness_model_efforts: BTreeMap<String, BTreeMap<String, String>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub registry_agents: Vec<RegistryAgentCandidate>,
    pub registry_synced_at_ms: Option<i64>,
    pub active_pane: ConnectPane,
    pub left_selected: usize,
    pub left_scroll: usize,
    pub right_selected: usize,
    pub right_scroll: usize,
    pub filter: TextInput,
    pub filtering: bool,
    pub form: Option<Box<HarnessForm>>,
    pub pending_consent: Option<Box<RunnerConsent>>,
    pub pending_delete: Option<String>,
    pub login: Option<(String, HarnessLoginStatus)>,
    pub status: String,
    pub status_is_error: bool,
}

impl ConnectScreen {
    pub(crate) fn from_snapshot(snapshot: SetupSnapshot, first_run: bool) -> Self {
        let mut screen = Self {
            first_run,
            loading: true,
            configured: Vec::new(),
            settings: LocalSettings::default(),
            profiles: Vec::new(),
            harness_models: BTreeMap::new(),
            harness_effort_options: BTreeMap::new(),
            harness_model_effort_options: BTreeMap::new(),
            harness_model_efforts: BTreeMap::new(),
            harness_current_effort: BTreeMap::new(),
            registry_agents: Vec::new(),
            registry_synced_at_ms: None,
            active_pane: ConnectPane::Configured,
            left_selected: 0,
            left_scroll: 0,
            right_selected: 0,
            right_scroll: 0,
            filter: TextInput::default(),
            filtering: false,
            form: None,
            pending_consent: None,
            pending_delete: None,
            login: None,
            status: String::new(),
            status_is_error: false,
        };
        if let Some(error) = snapshot.load_error.clone() {
            screen.status = t!(connect::DATA_LOAD_FAILED, error = error).into_owned();
            screen.status_is_error = true;
        }
        screen.apply_snapshot(snapshot);
        screen.first_run = first_run && screen.configured.is_empty();
        screen
    }

    pub(crate) fn apply_snapshot(&mut self, snapshot: SetupSnapshot) {
        self.loading = false;
        self.configured = snapshot.harnesses;
        self.settings = snapshot.settings;
        self.profiles = snapshot.profiles;
        self.harness_models = snapshot.harness_models;
        self.harness_effort_options = snapshot.harness_effort_options;
        self.harness_model_effort_options = snapshot.harness_model_effort_options;
        self.harness_model_efforts = snapshot.harness_model_efforts;
        self.harness_current_effort = snapshot.harness_current_effort;
        self.registry_agents = snapshot.catalog.agents;
        self.registry_synced_at_ms = snapshot.catalog.synced_at_ms;
        self.first_run = self.first_run && self.configured.is_empty();
        self.clamp_selections();
    }

    pub(crate) fn clamp_selections(&mut self) {
        let left_total = 2 + self.configured.len();
        self.left_selected = self.left_selected.min(left_total.saturating_sub(1));
        let reg_len = self.filtered_registry().len();
        self.right_selected = self.right_selected.min(reg_len.saturating_sub(1));
    }

    pub(crate) fn filtered_registry(&self) -> Vec<&RegistryAgentCandidate> {
        let query = self.filter.value().trim().to_ascii_lowercase();
        self.registry_agents
            .iter()
            .filter(|agent| {
                query.is_empty()
                    || agent.id.to_ascii_lowercase().contains(&query)
                    || agent.name.to_ascii_lowercase().contains(&query)
                    || agent.description.to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn is_configured(&self, id: &str) -> bool {
        self.configured.iter().any(|(known, _)| known == id)
    }

    pub(crate) fn select_configured(&mut self, id: &str) {
        if let Some(index) = self.configured.iter().position(|(known, _)| known == id) {
            self.left_selected = 2 + index;
        }
    }

    pub(crate) fn selected_configured(&self) -> Option<&(String, Harness)> {
        if self.active_pane != ConnectPane::Configured || self.left_selected < 2 {
            return None;
        }
        self.configured.get(self.left_selected - 2)
    }
}
