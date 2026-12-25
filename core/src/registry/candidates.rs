use std::collections::BTreeSet;

use anyhow::ensure;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{ActiveOrchestration, DelegationPolicy, TierMode};
use crate::strings::registry::{
    CANDIDATE_HARNESS_EMPTY, CANDIDATE_LISTED_TWICE, CONCURRENCY_LIMIT_LISTED_TWICE,
    CONCURRENCY_LIMIT_TOO_LOW, INTELLIGENCE_RANK_OUT_OF_RANGE,
};

pub const DEFAULT_INTELLIGENCE_RANK: u8 = 5;
pub const MAX_INTELLIGENCE_RANK: u8 = 10;

fn default_intelligence_rank() -> u8 {
    DEFAULT_INTELLIGENCE_RANK
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierCandidate {
    pub harness_id: String,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_intelligence_rank")]
    pub intelligence_rank: u8,
}

impl TierCandidate {
    pub fn new(harness_id: impl Into<String>) -> Self {
        Self {
            harness_id: harness_id.into(),
            model_id: None,
            effort: None,
            intelligence_rank: DEFAULT_INTELLIGENCE_RANK,
        }
    }

    pub fn with_model(mut self, model_id: Option<String>) -> Self {
        self.model_id = model_id;
        self
    }

    pub fn with_effort(mut self, effort: Option<String>) -> Self {
        self.effort = effort;
        self
    }

    pub fn name(&self) -> String {
        let model = self.model_id.iter().map(|model| format!("/{model}"));
        let effort = self.effort.iter().map(|effort| format!("@{effort}"));
        std::iter::once(self.harness_id.clone())
            .chain(model)
            .chain(effort)
            .collect()
    }

    pub fn runs_same_composition_as(&self, other: &Self) -> bool {
        self.harness_id == other.harness_id
            && self.model_id == other.model_id
            && self.effort == other.effort
    }

    fn may_have_run(&self, harness_id: &str, model: Option<&str>, effort: Option<&str>) -> bool {
        self.harness_id == harness_id
            && (self.model_id.is_none() || self.model_id.as_deref() == model)
            && (self.effort.is_none() || self.effort.as_deref() == effort)
    }

    pub(crate) fn trimmed(&self) -> Self {
        Self {
            harness_id: self.harness_id.trim().to_owned(),
            model_id: non_empty(self.model_id.as_deref()),
            effort: non_empty(self.effort.as_deref()),
            intelligence_rank: self.intelligence_rank,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcurrencyLimit {
    pub harness_id: String,
    #[serde(default)]
    pub model_id: Option<String>,
    pub max_concurrent: u32,
}

impl ConcurrencyLimit {
    pub(crate) fn trimmed(&self) -> Self {
        Self {
            harness_id: self.harness_id.trim().to_owned(),
            model_id: non_empty(self.model_id.as_deref()),
            max_concurrent: self.max_concurrent,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessDefaults {
    pub harness_id: String,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierSetup {
    pub tier_mode: TierMode,
    pub lead_harness: Option<String>,
    pub lead_model: Option<String>,
    pub lead_effort: Option<String>,
    pub middle_candidates: Vec<TierCandidate>,
    pub worker_candidates: Vec<TierCandidate>,
    pub concurrency_limits: Vec<ConcurrencyLimit>,
    pub delegation_policy: DelegationPolicy,
    pub delegation_timeout_secs: u64,
    pub allow_automated_workers: bool,
}

impl TierSetup {
    pub fn active_orchestration(&self) -> Option<ActiveOrchestration> {
        if !self.allow_automated_workers || self.tier_mode == TierMode::Solo {
            return None;
        }
        let three_tier = self.tier_mode == TierMode::ThreeTier;
        if self.worker_candidates.is_empty() || (three_tier && self.middle_candidates.is_empty()) {
            return None;
        }
        Some(ActiveOrchestration {
            middle: if three_tier {
                self.middle_candidates.clone()
            } else {
                Vec::new()
            },
            worker: self.worker_candidates.clone(),
            delegation_policy: self.delegation_policy,
        })
    }

    pub fn revision(&self) -> anyhow::Result<String> {
        Ok(hex::encode(Sha256::digest(serde_json::to_vec(self)?)))
    }
}

pub(crate) fn candidate_that_ran<'a>(
    candidates: &'a [TierCandidate],
    harness_id: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> Option<&'a TierCandidate> {
    let of_harness = || {
        candidates
            .iter()
            .filter(|candidate| candidate.harness_id == harness_id)
    };
    of_harness()
        .filter(|candidate| candidate.may_have_run(harness_id, model, effort))
        .max_by_key(|candidate| (candidate.model_id.is_some(), candidate.effort.is_some()))
        .or_else(|| match (model, of_harness().count()) {
            (None, 1) => of_harness().next(),
            _ => None,
        })
}

pub fn validate_tier_candidates(candidates: &[TierCandidate]) -> anyhow::Result<()> {
    let mut names = BTreeSet::new();
    for candidate in candidates {
        ensure!(
            !candidate.harness_id.is_empty(),
            t!(CANDIDATE_HARNESS_EMPTY).to_string()
        );
        ensure!(
            (1..=MAX_INTELLIGENCE_RANK).contains(&candidate.intelligence_rank),
            t!(
                INTELLIGENCE_RANK_OUT_OF_RANGE,
                candidate = candidate.name(),
                max = MAX_INTELLIGENCE_RANK
            )
            .to_string()
        );
        ensure!(
            names.insert(candidate.name()),
            t!(CANDIDATE_LISTED_TWICE, candidate = candidate.name()).to_string()
        );
    }
    Ok(())
}

pub fn validate_concurrency_limits(limits: &[ConcurrencyLimit]) -> anyhow::Result<()> {
    let mut scopes = BTreeSet::new();
    for limit in limits {
        let scope = TierCandidate::new(limit.harness_id.clone())
            .with_model(limit.model_id.clone())
            .name();
        ensure!(
            !limit.harness_id.is_empty(),
            t!(CANDIDATE_HARNESS_EMPTY).to_string()
        );
        ensure!(
            limit.max_concurrent > 0,
            t!(CONCURRENCY_LIMIT_TOO_LOW, scope = scope).to_string()
        );
        ensure!(
            scopes.insert(scope.clone()),
            t!(CONCURRENCY_LIMIT_LISTED_TWICE, scope = scope).to_string()
        );
    }
    Ok(())
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
