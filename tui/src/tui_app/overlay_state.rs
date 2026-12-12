use std::collections::BTreeMap;

use acpc_core::{
    FusionProfile, Harness, LocalSettings, RegistryAgentCandidate, RegistryResolution, TierMode,
};
use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth, SessionModel};
use acpc_protocol::local_sessions::LocalSessionSummary;

use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::form_state::FormState;
use crate::tui_app::text_input::TextInput;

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

#[derive(Clone)]
pub struct HarnessForm {
    pub original_id: Option<String>,
    pub command_line: TextInput,
    pub default_model: TextInput,
    pub id_override: TextInput,
    pub id_touched: bool,
    pub env: TextInput,
    pub login: TextInput,
    pub consumer_subscription: bool,
    pub show_advanced: bool,
    pub focused: usize,
    pub error: String,
    pub probe_status: Option<Result<String, String>>,
    pub probed_models: Vec<SessionModel>,
    pub hint: String,
}

impl HarnessForm {
    pub fn empty() -> Self {
        Self {
            original_id: None,
            command_line: TextInput::default(),
            default_model: TextInput::default(),
            id_override: TextInput::default(),
            id_touched: false,
            env: TextInput::default(),
            login: TextInput::default(),
            consumer_subscription: false,
            show_advanced: false,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: Vec::new(),
            hint: String::new(),
        }
    }

    pub fn prefill_from_registry(agent: &RegistryAgentCandidate) -> Self {
        let cmd_line = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args } => format_cmd_line(command, args),
            RegistryResolution::PackageRunner { command, args, .. } => {
                format_cmd_line(command, args)
            }
            RegistryResolution::Unavailable {
                expected_binary,
                suggested_args,
            } => format_cmd_line(expected_binary.as_deref().unwrap_or(""), suggested_args),
        };
        let hint = agent
            .website
            .as_deref()
            .or(agent.repository.as_deref())
            .map(|url| format!("Install info: {url}"))
            .unwrap_or_default();
        Self {
            original_id: None,
            command_line: TextInput::new(cmd_line),
            default_model: TextInput::default(),
            id_override: TextInput::new(agent.id.clone()),
            id_touched: true,
            env: TextInput::default(),
            login: TextInput::default(),
            consumer_subscription: false,
            show_advanced: false,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: Vec::new(),
            hint,
        }
    }

    pub fn from_existing(id: &str, harness: &Harness, cached_models: Vec<SessionModel>) -> Self {
        let env = harness
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        let login = harness
            .login
            .as_ref()
            .map(|cfg| format_cmd_line(&cfg.command, &cfg.args))
            .unwrap_or_default();
        let has_advanced = !env.is_empty() || !login.is_empty() || harness.consumer_subscription;
        Self {
            original_id: Some(id.to_owned()),
            command_line: TextInput::new(format_cmd_line(&harness.command, &harness.args)),
            default_model: TextInput::new(harness.default_model.clone().unwrap_or_default()),
            id_override: TextInput::new(id.to_owned()),
            id_touched: true,
            env: TextInput::new(env),
            login: TextInput::new(login),
            consumer_subscription: harness.consumer_subscription,
            show_advanced: has_advanced,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: cached_models,
            hint: String::new(),
        }
    }

    pub fn derived_id(&self) -> String {
        if self.id_touched && !self.id_override.value().trim().is_empty() {
            return self.id_override.value().trim().to_owned();
        }
        derive_id_from_command(self.command_line.value())
    }

    pub fn focus_slots(&self) -> Vec<HarnessFormSlot> {
        let mut slots = vec![
            HarnessFormSlot::CommandLine,
            HarnessFormSlot::DefaultModel,
            HarnessFormSlot::ToggleAdvanced,
        ];
        if self.show_advanced {
            slots.push(HarnessFormSlot::IdOverride);
            slots.push(HarnessFormSlot::Env);
            slots.push(HarnessFormSlot::Login);
            slots.push(HarnessFormSlot::ConsumerSub);
        }
        slots.push(HarnessFormSlot::Probe);
        slots.push(HarnessFormSlot::Save);
        slots.push(HarnessFormSlot::Cancel);
        slots
    }

    pub fn focused_slot(&self) -> HarnessFormSlot {
        let slots = self.focus_slots();
        slots[self.focused.min(slots.len().saturating_sub(1))]
    }

    pub fn to_harness(&self) -> Result<(String, Harness), String> {
        let tokens = split_tokens(self.command_line.value());
        let Some(command) = tokens.first().cloned() else {
            return Err("Command is required (e.g. lh acp or codex-acp).".to_owned());
        };
        let args = tokens[1..].to_vec();
        let id = self.derived_id();
        if id.is_empty() {
            return Err("Could not derive Harness ID; set one under Advanced options.".to_owned());
        }
        let mut env = BTreeMap::new();
        for pair in self
            .env
            .value()
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let Some((k, v)) = pair.split_once('=') else {
                return Err(format!("Invalid env entry '{pair}'; use KEY=VALUE."));
            };
            env.insert(k.trim().to_owned(), v.trim().to_owned());
        }
        let login_tokens = split_tokens(self.login.value());
        let login =
            login_tokens
                .first()
                .map(|cmd| acpc_protocol::capabilities::HarnessLoginConfig {
                    command: cmd.clone(),
                    args: login_tokens[1..].to_vec(),
                });
        let default_model = non_empty(self.default_model.value());
        Ok((
            id,
            Harness {
                command,
                args,
                env,
                login,
                consumer_subscription: self.consumer_subscription,
                default_model,
            },
        ))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HarnessFormSlot {
    CommandLine,
    DefaultModel,
    ToggleAdvanced,
    IdOverride,
    Env,
    Login,
    ConsumerSub,
    Probe,
    Save,
    Cancel,
}

#[derive(Clone)]
pub struct RunnerConsent {
    pub id: String,
    pub name: String,
    pub runner: String,
    pub package: String,
    pub command: String,
    pub args: Vec<String>,
    pub runner_available: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelPickerTarget {
    ActiveSession,
    HarnessDefault { harness_id_index: usize },
    SetupTierLead,
    SetupTierMiddle,
    SetupTierWorker,
    FormDefaultModel,
}

#[derive(Clone)]
pub struct ModelPickerState {
    pub title: String,
    pub harness_id: String,
    pub models: Vec<SessionModel>,
    pub current_model: Option<String>,
    pub query: TextInput,
    pub selected: usize,
    pub scroll: usize,
    pub allow_save_default: bool,
    pub target: ModelPickerTarget,
    pub return_to_setup: Option<Box<SetupScreen>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TierRow {
    LeadHarness,
    MiddleHarness,
    WorkerHarness,
    AuthorizeWorkers,
    Profile,
    SaveDefaults,
    ApplySession,
}

#[derive(Clone)]
pub struct SetupScreen {
    pub first_run: bool,
    pub step: SetupStep,
    pub configured: Vec<(String, Harness)>,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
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
    pub tier_mode: TierMode,
    pub lead_harness: String,
    pub lead_model: String,
    pub middle_harness: String,
    pub middle_model: String,
    pub worker_harness: String,
    pub worker_model: String,
    pub allow_automated_workers: bool,
    pub profiles: Vec<FusionProfile>,
    pub selected_profile: usize,
    pub saving_profile: Option<TextInput>,
    pub tier_focused: usize,
    pub model_selected: usize,
    pub status: String,
    pub status_is_error: bool,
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
            configured: Vec::new(),
            harness_models: BTreeMap::new(),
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
            tier_mode: TierMode::Solo,
            lead_harness: String::new(),
            lead_model: String::new(),
            middle_harness: String::new(),
            middle_model: String::new(),
            worker_harness: String::new(),
            worker_model: String::new(),
            allow_automated_workers: false,
            profiles: Vec::new(),
            selected_profile: 0,
            saving_profile: None,
            tier_focused: 0,
            model_selected: 0,
            status: String::new(),
            status_is_error: false,
        };
        screen.apply_snapshot(snapshot, active_harness, active_model);
        screen
    }

    pub fn apply_snapshot(
        &mut self,
        snapshot: SetupSnapshot,
        active_harness: &str,
        active_model: Option<&str>,
    ) {
        self.configured = snapshot.harnesses;
        self.harness_models = snapshot.harness_models;
        self.registry_agents = snapshot.catalog.agents;
        self.registry_synced_at_ms = snapshot.catalog.synced_at_ms;
        self.profiles = snapshot.profiles;
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        let fallback = names.first().cloned().unwrap_or_default();
        let settings: LocalSettings = snapshot.settings;
        self.tier_mode = settings.tier_mode;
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
        self.lead_model = settings
            .lead_model
            .or_else(|| active_model.map(str::to_owned))
            .unwrap_or_default();
        self.middle_model = settings.middle_model.unwrap_or_default();
        self.worker_model = settings.worker_model.unwrap_or_default();
        self.allow_automated_workers = settings.allow_automated_workers;
        self.clamp_selections();
    }

    pub fn clamp_selections(&mut self) {
        let left_total = 2 + self.configured.len();
        self.left_selected = self.left_selected.min(left_total.saturating_sub(1));
        let reg_len = self.filtered_registry().len();
        self.right_selected = self.right_selected.min(reg_len.saturating_sub(1));
        let tier_len = self.tier_rows().len();
        self.tier_focused = self.tier_focused.min(tier_len.saturating_sub(1));
        let model_len = self.model_rows_count();
        self.model_selected = self.model_selected.min(model_len.saturating_sub(1));
        self.selected_profile = self
            .selected_profile
            .min(self.profiles.len().saturating_sub(1));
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
        let mut rows = vec![TierRow::LeadHarness];
        if self.tier_mode == TierMode::ThreeTier {
            rows.push(TierRow::MiddleHarness);
        }
        if self.tier_mode != TierMode::Solo {
            rows.push(TierRow::WorkerHarness);
            rows.push(TierRow::AuthorizeWorkers);
        }
        rows.push(TierRow::Profile);
        rows.push(TierRow::SaveDefaults);
        if !self.first_run {
            rows.push(TierRow::ApplySession);
        }
        rows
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

#[derive(Clone)]
pub struct BridgeOverlay {
    pub origin: TextInput,
    pub token: TextInput,
    pub focused: usize,
    pub connected: bool,
    pub error: String,
}

#[derive(Clone)]
pub enum Overlay {
    Help {
        scroll: usize,
    },
    Setup(Box<SetupScreen>),
    ModelPicker(Box<ModelPickerState>),
    SwitchHarness {
        harnesses: Vec<String>,
        selected: usize,
        scroll: usize,
    },
    Sessions {
        sessions: Vec<LocalSessionSummary>,
        selected: usize,
        scroll: usize,
    },
    Research {
        depth: ResearchDepth,
        topic: TextInput,
    },
    Login {
        harness: String,
        status: HarnessLoginStatus,
    },
    Bridge(BridgeOverlay),
    Form(FormState),
}

pub fn split_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

pub fn format_cmd_line(command: &str, args: &[String]) -> String {
    if command.is_empty() {
        return String::new();
    }
    if args.is_empty() {
        return command.to_owned();
    }
    let mut parts = vec![quote_if_needed(command)];
    for arg in args {
        parts.push(quote_if_needed(arg));
    }
    parts.join(" ")
}

fn quote_if_needed(token: &str) -> String {
    if token.chars().any(char::is_whitespace) {
        format!("\"{token}\"")
    } else {
        token.to_owned()
    }
}

pub fn derive_id_from_command(cmd_line: &str) -> String {
    let tokens = split_tokens(cmd_line);
    let Some(first) = tokens.first() else {
        return String::new();
    };
    let basename = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let stripped = basename
        .strip_suffix(".exe")
        .or_else(|| basename.strip_suffix(".cmd"))
        .unwrap_or(basename);
    let cleaned: String = stripped
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .collect();
    if cleaned.eq_ignore_ascii_case("npx") || cleaned.eq_ignore_ascii_case("uvx") {
        for tok in tokens.iter().skip(1) {
            if !tok.starts_with('-') {
                let pkg = tok
                    .rsplit('/')
                    .next()
                    .unwrap_or(tok)
                    .split('@')
                    .next()
                    .unwrap_or(tok);
                let derived: String = pkg
                    .chars()
                    .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
                    .collect();
                if !derived.is_empty() {
                    return derived;
                }
            }
        }
    }
    cleaned
}

pub fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
