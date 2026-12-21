use std::collections::BTreeMap;

use acpc_core::{Harness, DelegationPolicy, LocalSettings, RegistryAgentCandidate, TierMode};
use acpc_protocol::capabilities::{
    HarnessLoginStatus, SessionConfigChoice, SessionModel, filter_models,
};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::orchestration::Tier;

use crate::tui_app::background::SetupSnapshot;
pub use crate::tui_app::command_line::{format_cmd_line, non_empty};
use crate::tui_app::form_state::FormState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::worker_tree::WorkerKey;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetupStep {
    Harnesses = 0,
    Tiers = 1,
    Models = 2,
}

impl SetupStep {
    pub const ALL: &'static [SetupStep] = &[Self::Harnesses, Self::Tiers, Self::Models];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Tiers,
            2 => Self::Models,
            _ => Self::Harnesses,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Harnesses => "1 Harnesses",
            Self::Tiers => "2 Tiers",
            Self::Models => "3 Models",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HarnessPane {
    Configured,
    Registry,
}

pub use crate::tui_app::harness_form_state::{HarnessForm, HarnessFormSlot, RunnerConsent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelPickerTarget {
    ActiveSession,
    SessionTier(Tier),
    HarnessDefault { harness_id_index: usize },
    SetupTierLead,
    SetupTierMiddle,
    SetupTierWorker,
    FormDefaultModel,
}

#[derive(Clone, Debug)]
pub enum TierCommand {
    Model { query: String },
    Effort { level: Option<String> },
}

#[derive(Clone, Debug)]
pub struct TierTargetRow {
    pub tier: Tier,
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone)]
pub struct ModelPickerState {
    pub title: String,
    pub harness_id: String,
    pub models: Vec<SessionModel>,
    pub current_model: Option<String>,
    pub effort_options: Vec<SessionConfigChoice>,
    pub fallback_effort_options: Vec<SessionConfigChoice>,
    pub model_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub model_efforts: BTreeMap<String, String>,
    pub probing_model: Option<String>,
    pub effort_selected: usize,
    pub loading: bool,
    pub query: TextInput,
    pub selected: usize,
    pub scroll: usize,
    pub allow_save_default: bool,
    pub target: ModelPickerTarget,
    pub return_to_setup: Option<Box<SetupScreen>>,
}

impl ModelPickerState {
    pub fn highlighted_model_id(&self) -> Option<String> {
        filter_models(
            &self.models,
            self.current_model.as_deref(),
            self.query.value(),
        )
        .matches
        .get(self.selected)
        .map(|model| model.id.clone())
    }

    pub fn has_only_legacy_placeholder(&self) -> bool {
        !self.models.is_empty()
            && self
                .models
                .iter()
                .all(|model| model.id.eq_ignore_ascii_case("default"))
    }

    pub fn highlighted_model_probed(&self) -> bool {
        self.highlighted_model_id()
            .is_some_and(|model_id| self.model_effort_options.contains_key(&model_id))
    }

    pub fn sync_effort_to_highlighted(&mut self) {
        let Some(model_id) = self.highlighted_model_id() else {
            return;
        };
        self.effort_options = self
            .model_effort_options
            .get(&model_id)
            .cloned()
            .unwrap_or_else(|| self.fallback_effort_options.clone());
        let preferred = self.model_efforts.get(&model_id).cloned();
        self.effort_selected = preferred
            .as_deref()
            .and_then(|current| {
                self.effort_options.iter().position(|choice| {
                    choice.value.eq_ignore_ascii_case(current)
                        || choice.name.eq_ignore_ascii_case(current)
                })
            })
            .unwrap_or(0);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TierRow {
    Mode,
    LeadHarness,
    MiddleHarness,
    WorkerHarness,
    DelegationPolicy,
    SaveDefaults,
    ApplySession,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TierDropdown {
    pub row: TierRow,
    pub selected: usize,
    pub scroll: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TierDraft {
    pub tier_mode: TierMode,
    pub delegation_policy: DelegationPolicy,
    pub lead_harness: String,
    pub lead_model: String,
    pub lead_effort: String,
    pub middle_harness: String,
    pub middle_model: String,
    pub middle_effort: String,
    pub worker_harness: String,
    pub worker_model: String,
    pub worker_effort: String,
}

#[derive(Clone)]
pub struct SetupScreen {
    pub first_run: bool,
    pub step: SetupStep,
    pub loading: bool,
    pub configured: Vec<(String, Harness)>,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_model_effort_options: BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    pub harness_model_efforts: BTreeMap<String, BTreeMap<String, String>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub registry_agents: Vec<RegistryAgentCandidate>,
    pub registry_synced_at_ms: Option<i64>,
    pub active_pane: HarnessPane,
    pub left_selected: usize,
    pub left_scroll: usize,
    pub right_selected: usize,
    pub right_scroll: usize,
    pub filter: TextInput,
    pub filtering: bool,
    pub form: Option<Box<HarnessForm>>,
    pub pending_consent: Option<Box<RunnerConsent>>,
    pub pending_delete: Option<String>,
    pub tier_mode: TierMode,
    pub delegation_policy: DelegationPolicy,
    pub lead_harness: String,
    pub lead_model: String,
    pub lead_effort: String,
    pub middle_harness: String,
    pub middle_model: String,
    pub middle_effort: String,
    pub worker_harness: String,
    pub worker_model: String,
    pub worker_effort: String,
    pub tier_focused: usize,
    pub tier_dropdown: Option<TierDropdown>,
    pub saved_draft: Option<TierDraft>,
    pub pending_discard: bool,
    pub model_selected: usize,
    pub model_scroll: usize,
    pub status: String,
    pub status_is_error: bool,
}

pub fn mark_setup_saved(state: &mut crate::tui_app::state::TuiState, apply: &crate::tui_app::input::FusionApply) {
    let Some(Overlay::Setup(setup)) = state.overlay.as_mut() else {
        return;
    };
    let mut baseline = setup.saved_draft.take().unwrap_or_else(|| setup.tier_draft());
    baseline.tier_mode = apply.tier_mode;
    baseline.delegation_policy = apply.delegation_policy;
    baseline.lead_harness = apply.lead_harness.clone();
    baseline.lead_model = apply.lead_model.clone().unwrap_or_default();
    baseline.lead_effort = apply.lead_effort.clone().unwrap_or_default();
    if apply.middle_harness.is_some() {
        baseline.middle_harness = apply.middle_harness.clone().unwrap_or_default();
        baseline.middle_model = apply.middle_model.clone().unwrap_or_default();
        baseline.middle_effort = apply.middle_effort.clone().unwrap_or_default();
    }
    if apply.worker_harness.is_some() {
        baseline.worker_harness = apply.worker_harness.clone().unwrap_or_default();
        baseline.worker_model = apply.worker_model.clone().unwrap_or_default();
        baseline.worker_effort = apply.worker_effort.clone().unwrap_or_default();
    }
    setup.saved_draft = Some(baseline);
    setup.pending_discard = false;
}

impl SetupScreen {
    pub fn from_snapshot(
        snapshot: SetupSnapshot,
        first_run: bool,
        step: SetupStep,
        active_harness: &str,
        active_model: Option<&str>,
    ) -> Self {
        let mut screen = Self {
            first_run,
            step,
            loading: true,
            configured: Vec::new(),
            harness_models: BTreeMap::new(),
            harness_effort_options: BTreeMap::new(),
            harness_model_effort_options: BTreeMap::new(),
            harness_model_efforts: BTreeMap::new(),
            harness_current_effort: BTreeMap::new(),
            registry_agents: Vec::new(),
            registry_synced_at_ms: None,
            active_pane: HarnessPane::Configured,
            left_selected: 0,
            left_scroll: 0,
            right_selected: 0,
            right_scroll: 0,
            filter: TextInput::default(),
            filtering: false,
            form: None,
            pending_consent: None,
            pending_delete: None,
            tier_mode: TierMode::Solo,
            delegation_policy: DelegationPolicy::Flexible,
            lead_harness: String::new(),
            lead_model: String::new(),
            lead_effort: String::new(),
            middle_harness: String::new(),
            middle_model: String::new(),
            middle_effort: String::new(),
            worker_harness: String::new(),
            worker_model: String::new(),
            worker_effort: String::new(),
            tier_focused: 0,
            tier_dropdown: None,
            saved_draft: None,
            pending_discard: false,
            model_selected: 0,
            model_scroll: 0,
            status: String::new(),
            status_is_error: false,
        };
        if let Some(error) = snapshot.load_error.clone() {
            screen.status = format!("Setup data load failed: {error}");
            screen.status_is_error = true;
        }
        screen.apply_snapshot(snapshot, active_harness, active_model);
        screen.first_run = screen.configured.is_empty();
        screen
    }

    pub fn apply_snapshot(
        &mut self,
        snapshot: SetupSnapshot,
        active_harness: &str,
        active_model: Option<&str>,
    ) {
        let adopt_tier_values = self.loading;
        self.loading = false;
        self.configured = snapshot.harnesses;
        self.first_run = self.configured.is_empty();
        self.harness_models = snapshot.harness_models;
        self.harness_effort_options = snapshot.harness_effort_options;
        self.harness_model_effort_options = snapshot.harness_model_effort_options;
        self.harness_model_efforts = snapshot.harness_model_efforts;
        self.harness_current_effort = snapshot.harness_current_effort;
        self.registry_agents = snapshot.catalog.agents;
        self.registry_synced_at_ms = snapshot.catalog.synced_at_ms;
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        let fallback = names.first().cloned().unwrap_or_default();
        let tier_preferences = snapshot.tier_preferences;
        let settings: LocalSettings = snapshot.settings;
        if adopt_tier_values {
            self.tier_mode = settings.tier_mode;
            self.delegation_policy = settings.delegation_policy;
            self.pending_discard = false;
            self.lead_harness =
                if !active_harness.is_empty() && names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            self.worker_harness = settings
                .worker_harness
                .filter(|id| names.contains(id))
                .or_else(|| names.iter().find(|id| *id != &self.lead_harness).cloned())
                .unwrap_or_else(|| self.lead_harness.clone());
            self.middle_harness = settings
                .middle_harness
                .filter(|id| names.contains(id))
                .unwrap_or_else(|| self.worker_harness.clone());
            let lead_preference = tier_preferences.get(&(Tier::Lead, self.lead_harness.clone()));
            let middle_preference =
                tier_preferences.get(&(Tier::Middle, self.middle_harness.clone()));
            let worker_preference =
                tier_preferences.get(&(Tier::Worker, self.worker_harness.clone()));
            self.lead_model = lead_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.lead_model)
                .or_else(|| active_model.map(str::to_owned))
                .unwrap_or_default();
            self.lead_effort = lead_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.middle_model = middle_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.middle_model)
                .unwrap_or_default();
            self.middle_effort = middle_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.worker_model = worker_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.worker_model)
                .unwrap_or_default();
            self.worker_effort = worker_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
        } else {
            if !names.contains(&self.lead_harness) {
                self.lead_harness = if names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            }
            if !names.contains(&self.worker_harness) {
                self.worker_harness = settings
                    .worker_harness
                    .filter(|id| names.contains(id))
                    .or_else(|| names.iter().find(|id| *id != &self.lead_harness).cloned())
                    .unwrap_or_else(|| self.lead_harness.clone());
            }
            if !names.contains(&self.middle_harness) {
                self.middle_harness = self.worker_harness.clone();
            }
        }
        if adopt_tier_values {
            self.saved_draft = Some(self.tier_draft());
        }
        self.clamp_selections();
    }

    pub fn tier_draft(&self) -> TierDraft {
        TierDraft {
            tier_mode: self.tier_mode,
            delegation_policy: self.delegation_policy,
            lead_harness: self.lead_harness.clone(),
            lead_model: self.lead_model.clone(),
            lead_effort: self.lead_effort.clone(),
            middle_harness: self.middle_harness.clone(),
            middle_model: self.middle_model.clone(),
            middle_effort: self.middle_effort.clone(),
            worker_harness: self.worker_harness.clone(),
            worker_model: self.worker_model.clone(),
            worker_effort: self.worker_effort.clone(),
        }
    }

    pub fn tiers_dirty(&self) -> bool {
        match &self.saved_draft {
            Some(saved) => *saved != self.tier_draft(),
            None => false,
        }
    }

    pub fn clamp_selections(&mut self) {
        let left_total = 2 + self.configured.len();
        self.left_selected = self.left_selected.min(left_total.saturating_sub(1));
        let reg_len = self.filtered_registry().len();
        self.right_selected = self.right_selected.min(reg_len.saturating_sub(1));
        let tier_rows = self.tier_rows();
        self.tier_focused = self.tier_focused.min(tier_rows.len().saturating_sub(1));
        let model_len = self.model_rows_count();
        self.model_selected = self.model_selected.min(model_len.saturating_sub(1));
        self.model_scroll = self.model_scroll.min(model_len.saturating_sub(1));
        if let Some(mut dd) = self.tier_dropdown {
            if self.configured.is_empty() || !tier_rows.contains(&dd.row) {
                self.tier_dropdown = None;
            } else {
                dd.selected = dd.selected.min(self.configured.len().saturating_sub(1));
                self.tier_dropdown = Some(dd);
            }
        }
    }

    pub fn filtered_registry(&self) -> Vec<&RegistryAgentCandidate> {
        let query = self.filter.value().trim().to_ascii_lowercase();
        self.registry_agents
            .iter()
            .filter(|agent| !self.configured.iter().any(|(id, _)| id == &agent.id))
            .filter(|agent| {
                query.is_empty()
                    || agent.id.to_ascii_lowercase().contains(&query)
                    || agent.name.to_ascii_lowercase().contains(&query)
                    || agent.description.to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn tier_rows(&self) -> Vec<TierRow> {
        let mut rows = vec![TierRow::Mode, TierRow::LeadHarness];
        if self.tier_mode == TierMode::ThreeTier {
            rows.push(TierRow::MiddleHarness);
        }
        if self.tier_mode != TierMode::Solo {
            rows.push(TierRow::WorkerHarness);
        }
        rows.push(TierRow::DelegationPolicy);
        rows.push(TierRow::SaveDefaults);
        if !self.first_run {
            rows.push(TierRow::ApplySession);
        }
        rows
    }

    pub fn harness_for_tier_row(&self, row: TierRow) -> Option<&str> {
        match row {
            TierRow::LeadHarness => Some(&self.lead_harness),
            TierRow::MiddleHarness => Some(&self.middle_harness),
            TierRow::WorkerHarness => Some(&self.worker_harness),
            _ => None,
        }
    }

    pub fn set_harness_for_tier_row(&mut self, row: TierRow, value: String) {
        match row {
            TierRow::LeadHarness => self.lead_harness = value,
            TierRow::MiddleHarness => self.middle_harness = value,
            TierRow::WorkerHarness => self.worker_harness = value,
            _ => {}
        }
    }

    pub fn model_rows_count(&self) -> usize {
        let tier_slots = match self.tier_mode {
            TierMode::Solo => 1,
            TierMode::TwoTier => 2,
            TierMode::ThreeTier => 3,
        };
        let tiers = if self.configured.is_empty() {
            0
        } else {
            tier_slots
        };
        self.configured.len() + tiers
    }

    pub fn consumer_warning_harnesses(&self) -> Vec<String> {
        if self.tier_mode == TierMode::Solo {
            return Vec::new();
        }
        let mut flagged = Vec::new();
        let is_consumer = |id: &str| {
            self.configured
                .iter()
                .find(|(hid, _)| hid == id)
                .is_some_and(|(_, h)| h.consumer_subscription)
        };
        if self.tier_mode == TierMode::ThreeTier && is_consumer(&self.middle_harness) {
            flagged.push(self.middle_harness.clone());
        }
        if is_consumer(&self.worker_harness) && !flagged.contains(&self.worker_harness) {
            flagged.push(self.worker_harness.clone());
        }
        flagged
    }
}

pub const BRIDGE_TOKEN_MASK: &str = "••••••••";

#[derive(Clone)]
pub struct BridgeOverlay {
    pub origin: TextInput,
    pub token: TextInput,
    pub focused: usize,
    pub enabled: bool,
    pub connected: bool,
    pub has_saved_token: bool,
    pub error: String,
}

impl BridgeOverlay {
    pub fn slot_count(&self) -> usize {
        if self.enabled || self.has_saved_token {
            4
        } else {
            3
        }
    }

    pub fn primary_label(&self) -> &'static str {
        if self.enabled {
            "Save & Reconnect"
        } else {
            "Enable & Connect"
        }
    }

    pub fn secondary_label(&self) -> &'static str {
        if self.enabled {
            "Disable Bridge"
        } else {
            "Clear saved"
        }
    }

    pub fn resolved_token(&self) -> Option<String> {
        let value = self.token.value().trim();
        if value == BRIDGE_TOKEN_MASK {
            None
        } else {
            Some(value.to_owned())
        }
    }

    pub fn inputs_valid(&self) -> bool {
        if self.origin.value().trim().is_empty() {
            return false;
        }
        let token = self.token.value().trim();
        if token.is_empty() {
            return false;
        }
        token != BRIDGE_TOKEN_MASK || self.has_saved_token
    }
}

pub fn session_matches(item: &LocalSessionSummary, query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return true;
    }
    item.id.to_string().contains(&query)
        || item.cwd.to_ascii_lowercase().contains(&query)
        || item
            .title
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains(&query)
        || item
            .harness
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains(&query)
}

pub enum Overlay {
    FirstRun {
        selected: usize,
    },
    Help {
        scroll: usize,
    },
    Setup(Box<SetupScreen>),
    ModelPicker(Box<ModelPickerState>),
    ModePicker {
        modes: Vec<SessionConfigChoice>,
        native: bool,
        selected: usize,
        scroll: usize,
    },
    SwitchHarness {
        harnesses: Vec<String>,
        selected: usize,
        scroll: usize,
    },
    Sessions {
        sessions: Vec<LocalSessionSummary>,
        selected: usize,
        scroll: usize,
        query: TextInput,
    },
    Login {
        harness: String,
        status: HarnessLoginStatus,
    },
    Bridge(BridgeOverlay),
    Form(FormState),
    WorkerInspector {
        worker: WorkerKey,
        scroll: usize,
    },
    Tree(Box<crate::tui_app::tree_overlay::TreeState>),
    TierPicker {
        command: TierCommand,
        rows: Vec<TierTargetRow>,
        selected: usize,
        scroll: usize,
    },
    EffortPicker {
        tier: Tier,
        harness_id: String,
        model_id: Option<String>,
        options: Vec<SessionConfigChoice>,
        selected: usize,
        scroll: usize,
    },
}
