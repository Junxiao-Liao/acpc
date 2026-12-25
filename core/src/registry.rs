use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acpc_protocol::capabilities::HarnessLoginConfig;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::strings::registry::{
    HARNESS_ID_CHARACTERS, HARNESS_ID_LENGTH, HARNESS_NOT_REGISTERED, NO_LOCAL_STATE_DIRECTORY,
    PROFILE_NAME_CHARACTERS, PROFILE_NAME_LENGTH, SESSION_CWD_NOT_UTF8,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    pub harnesses: BTreeMap<String, Harness>,
    pub handoff: Option<HandoffPolicy>,
    pub additional_directories: Vec<String>,
}

impl Registry {
    pub fn harness(&self, id: &str) -> anyhow::Result<&Harness> {
        self.harnesses
            .get(id)
            .ok_or_else(|| anyhow!(t!(HARNESS_NOT_REGISTERED, id = id).to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffPolicy {
    pub summarize_with: String,
    pub minimum_events: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Harness {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub login: Option<HarnessLoginConfig>,
    #[serde(default)]
    pub consumer_subscription: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

impl Harness {
    pub fn wire_cwd<'a>(&self, local_cwd: &'a Path) -> anyhow::Result<&'a str> {
        local_cwd
            .to_str()
            .ok_or_else(|| anyhow!(t!(SESSION_CWD_NOT_UTF8).to_string()))
    }

    pub fn login(&self) -> Option<&HarnessLoginConfig> {
        self.login.as_ref()
    }

    pub fn env(&self) -> &BTreeMap<String, String> {
        &self.env
    }

    pub fn consumer_subscription(&self) -> bool {
        self.consumer_subscription
    }

    pub fn default_model(&self) -> Option<&str> {
        self.default_model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub fn effective_model<'a>(&'a self, override_model: Option<&'a str>) -> Option<&'a str> {
        override_model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| self.default_model())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierMode {
    #[default]
    Solo,
    TwoTier,
    ThreeTier,
}

impl TierMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Solo => "solo",
            Self::TwoTier => "two_tier",
            Self::ThreeTier => "three_tier",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Solo => "1-tier",
            Self::TwoTier => "2-tier",
            Self::ThreeTier => "3-tier",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "solo" | "1" | "1-tier" | "single" => Some(Self::Solo),
            "two_tier" | "2" | "2-tier" | "two" => Some(Self::TwoTier),
            "three_tier" | "3" | "3-tier" | "three" => Some(Self::ThreeTier),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Solo => Self::TwoTier,
            Self::TwoTier => Self::ThreeTier,
            Self::ThreeTier => Self::Solo,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelegationPolicy {
    #[default]
    #[serde(alias = "encouraged")]
    Flexible,
    Coordinator,
}

impl DelegationPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flexible => "flexible",
            Self::Coordinator => "coordinator",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "flexible" | "encouraged" | "encourage" => Some(Self::Flexible),
            "coordinator" | "compulsory_coordinator" | "compulsory-coordinator" => {
                Some(Self::Coordinator)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSettings {
    #[serde(default = "default_storage_max_sessions")]
    pub max_sessions: u64,
    #[serde(default = "default_storage_max_session_age_days")]
    pub max_session_age_days: u64,
    #[serde(default = "default_storage_max_db_bytes")]
    pub max_db_bytes: u64,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            max_sessions: default_storage_max_sessions(),
            max_session_age_days: default_storage_max_session_age_days(),
            max_db_bytes: default_storage_max_db_bytes(),
        }
    }
}

fn default_storage_max_sessions() -> u64 {
    200
}

fn default_storage_max_session_age_days() -> u64 {
    90
}

fn default_storage_max_db_bytes() -> u64 {
    512 * 1024 * 1024
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSettings {
    pub tier_mode: TierMode,
    pub lead_harness: Option<String>,
    pub lead_model: Option<String>,
    pub middle_harness: Option<String>,
    pub middle_model: Option<String>,
    pub worker_harness: Option<String>,
    pub worker_model: Option<String>,
    pub allow_automated_workers: bool,
    #[serde(default)]
    pub delegation_policy: DelegationPolicy,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_approval_mode")]
    pub approval_mode: String,
    pub handoff: Option<HandoffPolicy>,
    pub additional_directories: Vec<String>,
    #[serde(default)]
    pub bridge_origin: Option<String>,
    #[serde(default)]
    pub bridge_enabled: bool,
    #[serde(default = "default_delegation_timeout_secs")]
    pub delegation_timeout_secs: u64,
    #[serde(default = "default_delegation_include_session_brief")]
    pub delegation_include_session_brief: bool,
    #[serde(default)]
    pub storage: StorageSettings,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self {
            tier_mode: TierMode::default(),
            lead_harness: None,
            lead_model: None,
            middle_harness: None,
            middle_model: None,
            worker_harness: None,
            worker_model: None,
            allow_automated_workers: false,
            delegation_policy: DelegationPolicy::default(),
            theme: default_theme(),
            approval_mode: default_approval_mode(),
            handoff: None,
            additional_directories: Vec::new(),
            bridge_origin: None,
            bridge_enabled: false,
            delegation_timeout_secs: default_delegation_timeout_secs(),
            delegation_include_session_brief: default_delegation_include_session_brief(),
            storage: StorageSettings::default(),
        }
    }
}

fn default_theme() -> String {
    "auto".to_owned()
}

fn default_approval_mode() -> String {
    "manual".to_owned()
}

pub fn default_delegation_timeout_secs() -> u64 {
    600
}

pub fn default_delegation_include_session_brief() -> bool {
    true
}

impl LocalSettings {
    pub fn effective_lead<'a>(&'a self, registry: &'a Registry) -> Option<&'a str> {
        self.lead_harness
            .as_deref()
            .filter(|id| registry.harnesses.contains_key(*id))
            .or_else(|| registry.harnesses.keys().next().map(String::as_str))
    }

    pub fn lead_model_for(&self, harness_id: &str, registry: &Registry) -> Option<&str> {
        let lead = self
            .lead_harness
            .as_deref()
            .or_else(|| self.effective_lead(registry));
        self.lead_model
            .as_deref()
            .filter(|_| lead == Some(harness_id))
    }

    pub fn active_orchestration(&self) -> Option<ActiveOrchestration> {
        if !self.allow_automated_workers {
            return None;
        }
        match self.tier_mode {
            TierMode::Solo => None,
            TierMode::TwoTier => {
                let worker = self.worker_harness.as_ref()?.clone();
                Some(ActiveOrchestration {
                    middle: None,
                    middle_model: None,
                    middle_model_override: false,
                    worker,
                    worker_model: self.worker_model.clone(),
                    worker_model_override: false,
                    delegation_policy: self.delegation_policy,
                })
            }
            TierMode::ThreeTier => {
                let worker = self.worker_harness.as_ref()?.clone();
                let middle = self.middle_harness.as_ref()?.clone();
                Some(ActiveOrchestration {
                    middle: Some(middle),
                    middle_model: self.middle_model.clone(),
                    middle_model_override: false,
                    worker,
                    worker_model: self.worker_model.clone(),
                    worker_model_override: false,
                    delegation_policy: self.delegation_policy,
                })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveOrchestration {
    pub middle: Option<String>,
    pub middle_model: Option<String>,
    pub middle_model_override: bool,
    pub worker: String,
    pub worker_model: Option<String>,
    pub worker_model_override: bool,
    pub delegation_policy: DelegationPolicy,
}

impl ActiveOrchestration {
    pub fn tier_mode(&self) -> TierMode {
        if self.middle.is_some() {
            TierMode::ThreeTier
        } else {
            TierMode::TwoTier
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FusionProfile {
    pub name: String,
    pub tier_mode: TierMode,
    pub lead_harness: String,
    pub lead_model: Option<String>,
    pub middle_harness: Option<String>,
    pub middle_model: Option<String>,
    pub worker_harness: Option<String>,
    pub worker_model: Option<String>,
    #[serde(default)]
    pub delegation_policy: DelegationPolicy,
}

pub fn validate_harness_id(id: &str) -> anyhow::Result<()> {
    let trimmed = id.trim();
    ensure!(
        !trimmed.is_empty() && trimmed.len() <= 120,
        t!(HARNESS_ID_LENGTH).to_string()
    );
    ensure!(
        trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')),
        t!(HARNESS_ID_CHARACTERS).to_string()
    );
    Ok(())
}

pub fn validate_profile_name(name: &str) -> anyhow::Result<()> {
    let trimmed = name.trim();
    ensure!(
        !trimmed.is_empty() && trimmed.len() <= 64,
        t!(PROFILE_NAME_LENGTH).to_string()
    );
    ensure!(
        trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ')),
        t!(PROFILE_NAME_CHARACTERS).to_string()
    );
    Ok(())
}

pub fn default_data_dir() -> anyhow::Result<PathBuf> {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|dir| dir.join("acpc"))
        .ok_or_else(|| anyhow!(t!(NO_LOCAL_STATE_DIRECTORY).to_string()))
}
