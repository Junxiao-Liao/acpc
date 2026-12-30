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

mod candidates;
mod settings;
mod tiers;

pub(crate) use candidates::candidate_that_ran;
pub use candidates::{
    ConcurrencyLimit, DEFAULT_INTELLIGENCE, HarnessDefaults, MAX_INTELLIGENCE, MAX_NOTE_CHARACTERS,
    TierCandidate, TierSetup, validate_concurrency_limits, validate_tier_candidates,
};
pub use settings::{
    HarnessDeletionImpact, LocalSettings, StorageSettings, default_delegation_include_session_brief,
};
pub use tiers::{ActiveOrchestration, DelegationPolicy, FusionProfile, TierMode};

const PROFILE_NAME_CHARACTERS_AT_MOST: usize = 200;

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
        !trimmed.is_empty() && trimmed.chars().count() <= PROFILE_NAME_CHARACTERS_AT_MOST,
        t!(PROFILE_NAME_LENGTH, max = PROFILE_NAME_CHARACTERS_AT_MOST).to_string()
    );
    ensure!(
        trimmed.chars().all(|ch| !ch.is_control() && ch != '/'),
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
