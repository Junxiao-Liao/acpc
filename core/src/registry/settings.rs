use serde::{Deserialize, Serialize};

use super::{
    ActiveOrchestration, ConcurrencyLimit, DelegationPolicy, HandoffPolicy, Registry,
    TierCandidate, TierMode, TierSetup,
};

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
    #[serde(default)]
    pub middle_candidates: Vec<TierCandidate>,
    #[serde(default)]
    pub worker_candidates: Vec<TierCandidate>,
    #[serde(default)]
    pub concurrency_limits: Vec<ConcurrencyLimit>,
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
            middle_candidates: Vec::new(),
            worker_candidates: Vec::new(),
            concurrency_limits: Vec::new(),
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
        self.tier_setup(None).active_orchestration()
    }

    pub fn tier_setup(&self, lead_effort: Option<String>) -> TierSetup {
        TierSetup {
            tier_mode: self.tier_mode,
            lead_harness: self.lead_harness.clone(),
            lead_model: self.lead_model.clone(),
            lead_effort,
            middle_candidates: self.middle_candidates.clone(),
            worker_candidates: self.worker_candidates.clone(),
            concurrency_limits: self.concurrency_limits.clone(),
            delegation_policy: self.delegation_policy,
            delegation_timeout_secs: self.delegation_timeout_secs,
            delegation_include_session_brief: self.delegation_include_session_brief,
            allow_automated_workers: self.allow_automated_workers,
        }
    }

    pub fn adopt_tier_setup(&mut self, setup: TierSetup) {
        self.tier_mode = setup.tier_mode;
        self.lead_harness = setup.lead_harness;
        self.lead_model = setup.lead_model;
        self.middle_candidates = setup.middle_candidates;
        self.worker_candidates = setup.worker_candidates;
        self.concurrency_limits = setup.concurrency_limits;
        self.delegation_policy = setup.delegation_policy;
        self.delegation_timeout_secs = setup.delegation_timeout_secs;
        self.delegation_include_session_brief = setup.delegation_include_session_brief;
        self.allow_automated_workers = setup.allow_automated_workers;
    }
}
