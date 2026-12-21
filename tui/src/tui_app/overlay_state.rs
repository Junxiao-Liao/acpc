use std::collections::BTreeMap;

use acpc_core::{DelegationPolicy, Harness, RegistryAgentCandidate, TierMode};
use acpc_protocol::capabilities::{
    HarnessLoginStatus, SessionConfigChoice, SessionModel, filter_models,
};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::orchestration::Tier;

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

pub fn mark_setup_saved(
    state: &mut crate::tui_app::state::TuiState,
    apply: &crate::tui_app::input::FusionApply,
) {
    let Some(Overlay::Setup(setup)) = state.overlay.as_mut() else {
        return;
    };
    let mut baseline = setup
        .saved_draft
        .take()
        .unwrap_or_else(|| setup.tier_draft());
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
