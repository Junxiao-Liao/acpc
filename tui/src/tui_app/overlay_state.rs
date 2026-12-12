use std::collections::BTreeMap;

use acpc_core::{
    FusionProfile, Harness, LocalSettings, RegistryAgentCandidate, RegistryResolution, TierMode,
};
use acpc_protocol::capabilities::{HarnessLoginStatus, ResearchDepth};
use acpc_protocol::local_sessions::LocalSessionSummary;

use crate::tui_app::form_state::FormState;

#[derive(Clone)]
pub struct HarnessForm {
    pub original_id: Option<String>,
    pub id: String,
    pub command: String,
    pub args: String,
    pub env: String,
    pub login: String,
    pub consumer_subscription: bool,
    pub focused: usize,
    pub error: String,
    pub probe_status: Option<Result<String, String>>,
    pub hint: String,
}

impl HarnessForm {
    pub fn empty() -> Self {
        Self {
            original_id: None,
            id: String::new(),
            command: String::new(),
            args: String::new(),
            env: String::new(),
            login: String::new(),
            consumer_subscription: false,
            focused: 0,
            error: String::new(),
            probe_status: None,
            hint: String::new(),
        }
    }

    pub fn prefill_from_registry(agent: &RegistryAgentCandidate) -> Self {
        let (command, args) = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args } => (command.clone(), args.join(" ")),
            RegistryResolution::PackageRunner { command, args, .. } => {
                (command.clone(), args.join(" "))
            }
            RegistryResolution::Unavailable {
                expected_binary,
                suggested_args,
            } => (
                expected_binary.clone().unwrap_or_default(),
                suggested_args.join(" "),
            ),
        };
        let hint = agent
            .website
            .as_deref()
            .or(agent.repository.as_deref())
            .map(|url| format!("Install info: {url}"))
            .unwrap_or_default();
        Self {
            original_id: None,
            id: agent.id.clone(),
            command,
            args,
            env: String::new(),
            login: String::new(),
            consumer_subscription: false,
            focused: 1,
            error: String::new(),
            probe_status: None,
            hint,
        }
    }

    pub fn from_existing(id: &str, harness: &Harness) -> Self {
        let env = harness
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        let login = harness
            .login
            .as_ref()
            .map(|cfg| {
                if cfg.args.is_empty() {
                    cfg.command.clone()
                } else {
                    format!("{} {}", cfg.command, cfg.args.join(" "))
                }
            })
            .unwrap_or_default();
        Self {
            original_id: Some(id.to_owned()),
            id: id.to_owned(),
            command: harness.command.clone(),
            args: harness.args.join(" "),
            env,
            login,
            consumer_subscription: harness.consumer_subscription,
            focused: 0,
            error: String::new(),
            probe_status: None,
            hint: String::new(),
        }
    }

    pub fn field_count() -> usize {
        8
    }

    pub fn to_harness(&self) -> Result<(String, Harness), String> {
        let id = self.id.trim().to_owned();
        if id.is_empty() {
            return Err("Harness ID is required.".to_owned());
        }
        let command = self.command.trim().to_owned();
        if command.is_empty() {
            return Err("Command is required.".to_owned());
        }
        let args = split_tokens(&self.args);
        let mut env = BTreeMap::new();
        for pair in self.env.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some((k, v)) = pair.split_once('=') else {
                return Err(format!("Invalid env entry '{pair}'; use KEY=VALUE."));
            };
            env.insert(k.trim().to_owned(), v.trim().to_owned());
        }
        let login_tokens = split_tokens(&self.login);
        let login =
            login_tokens
                .first()
                .map(|cmd| acpc_protocol::capabilities::HarnessLoginConfig {
                    command: cmd.clone(),
                    args: login_tokens[1..].to_vec(),
                });
        Ok((
            id,
            Harness {
                command,
                args,
                env,
                login,
                consumer_subscription: self.consumer_subscription,
            },
        ))
    }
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

#[derive(Clone)]
pub struct HarnessesOverlay {
    pub first_run: bool,
    pub configured: Vec<(String, Harness)>,
    pub registry_agents: Vec<RegistryAgentCandidate>,
    pub registry_synced_at_ms: Option<i64>,
    pub filter: String,
    pub filtering: bool,
    pub default_lead: Option<String>,
    pub selected: usize,
    pub form: Option<Box<HarnessForm>>,
    pub pending_consent: Option<Box<RunnerConsent>>,
    pub status: String,
    pub status_is_error: bool,
}

impl HarnessesOverlay {
    pub fn filtered_registry(&self) -> Vec<&RegistryAgentCandidate> {
        let query = self.filter.trim().to_ascii_lowercase();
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

    pub fn total_rows(&self) -> usize {
        self.configured.len() + 1 + self.filtered_registry().len() + 1
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FusionField {
    Mode,
    LeadHarness,
    LeadModel,
    MiddleHarness,
    MiddleModel,
    WorkerHarness,
    WorkerModel,
    AuthorizeWorkers,
    Profile,
    ApplySave,
    ApplySession,
}

#[derive(Clone)]
pub struct FusionOverlay {
    pub harnesses: Vec<String>,
    pub consumer_flags: BTreeMap<String, bool>,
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
    pub saving_profile_name: Option<String>,
    pub focused: usize,
    pub error: String,
}

impl FusionOverlay {
    pub fn from_state(
        harnesses: &BTreeMap<String, Harness>,
        settings: &LocalSettings,
        active_harness: &str,
        active_model: Option<&str>,
        profiles: Vec<FusionProfile>,
    ) -> Self {
        let names: Vec<String> = harnesses.keys().cloned().collect();
        let consumer_flags: BTreeMap<String, bool> = harnesses
            .iter()
            .map(|(k, v)| (k.clone(), v.consumer_subscription))
            .collect();
        let fallback = names.first().cloned().unwrap_or_default();
        let lead_harness =
            if !active_harness.is_empty() && names.iter().any(|n| n == active_harness) {
                active_harness.to_owned()
            } else {
                settings
                    .lead_harness
                    .clone()
                    .filter(|id| names.contains(id))
                    .unwrap_or_else(|| fallback.clone())
            };
        let worker_harness = settings
            .worker_harness
            .clone()
            .filter(|id| names.contains(id))
            .or_else(|| names.iter().find(|id| *id != &lead_harness).cloned())
            .unwrap_or_else(|| lead_harness.clone());
        let middle_harness = settings
            .middle_harness
            .clone()
            .filter(|id| names.contains(id))
            .unwrap_or_else(|| worker_harness.clone());
        let lead_model = active_model
            .map(str::to_owned)
            .or_else(|| settings.lead_model.clone())
            .unwrap_or_default();
        Self {
            harnesses: names,
            consumer_flags,
            tier_mode: settings.tier_mode,
            lead_harness,
            lead_model,
            middle_harness,
            middle_model: settings.middle_model.clone().unwrap_or_default(),
            worker_harness,
            worker_model: settings.worker_model.clone().unwrap_or_default(),
            allow_automated_workers: settings.allow_automated_workers,
            profiles,
            selected_profile: 0,
            saving_profile_name: None,
            focused: 0,
            error: String::new(),
        }
    }

    pub fn fields(&self) -> Vec<FusionField> {
        let mut list = vec![
            FusionField::Mode,
            FusionField::LeadHarness,
            FusionField::LeadModel,
        ];
        if self.tier_mode == TierMode::ThreeTier {
            list.push(FusionField::MiddleHarness);
            list.push(FusionField::MiddleModel);
        }
        if self.tier_mode != TierMode::Solo {
            list.push(FusionField::WorkerHarness);
            list.push(FusionField::WorkerModel);
            list.push(FusionField::AuthorizeWorkers);
        }
        list.push(FusionField::Profile);
        list.push(FusionField::ApplySave);
        list.push(FusionField::ApplySession);
        list
    }

    pub fn focused_field(&self) -> FusionField {
        let fields = self.fields();
        let idx = self.focused.min(fields.len().saturating_sub(1));
        fields[idx]
    }

    pub fn consumer_warning_harnesses(&self) -> Vec<String> {
        if self.tier_mode == TierMode::Solo {
            return Vec::new();
        }
        let mut flagged = Vec::new();
        if self.tier_mode == TierMode::ThreeTier
            && self
                .consumer_flags
                .get(&self.middle_harness)
                .copied()
                .unwrap_or(false)
        {
            flagged.push(self.middle_harness.clone());
        }
        if self
            .consumer_flags
            .get(&self.worker_harness)
            .copied()
            .unwrap_or(false)
            && !flagged.contains(&self.worker_harness)
        {
            flagged.push(self.worker_harness.clone());
        }
        flagged
    }
}

#[derive(Clone)]
pub struct BridgeOverlay {
    pub origin: String,
    pub token: String,
    pub focused: usize,
    pub connected: bool,
    pub error: String,
}

#[derive(Clone)]
pub enum Overlay {
    Help,
    Harnesses(HarnessesOverlay),
    Fusion(FusionOverlay),
    ModelSearch {
        query: String,
        selected: usize,
        return_to_fusion: Option<Box<FusionOverlay>>,
    },
    SwitchHarness {
        harnesses: Vec<String>,
        selected: usize,
    },
    Sessions {
        sessions: Vec<LocalSessionSummary>,
        selected: usize,
    },
    Research {
        depth: ResearchDepth,
        topic: String,
    },
    Login {
        harness: String,
        status: HarnessLoginStatus,
    },
    Bridge(BridgeOverlay),
    Form(FormState),
}

fn split_tokens(input: &str) -> Vec<String> {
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
