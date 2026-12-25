use acpc_protocol::orchestration::Tier;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::{Registry, TierCandidate};
use crate::strings::registry::{NO_USABLE_CANDIDATE, TIER_HAS_SEVERAL_CANDIDATES};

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

    pub fn label(self) -> &'static str {
        match self {
            Self::Flexible => "optional",
            Self::Coordinator => "required",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "optional" | "flexible" | "encouraged" | "encourage" => Some(Self::Flexible),
            "required" | "coordinator" | "compulsory_coordinator" | "compulsory-coordinator" => {
                Some(Self::Coordinator)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveOrchestration {
    pub middle: Vec<TierCandidate>,
    pub worker: Vec<TierCandidate>,
    pub delegation_policy: DelegationPolicy,
}

impl ActiveOrchestration {
    pub fn tier_mode(&self) -> TierMode {
        if self.middle.is_empty() {
            TierMode::TwoTier
        } else {
            TierMode::ThreeTier
        }
    }

    pub fn candidates(&self, tier: Tier) -> &[TierCandidate] {
        match tier {
            Tier::Lead => &[],
            Tier::Middle => &self.middle,
            Tier::Worker => &self.worker,
        }
    }

    pub fn candidates_to_choose_from(&self, tier: Tier) -> &[TierCandidate] {
        match self.candidates(tier) {
            [] | [_] => &[],
            several => several,
        }
    }

    pub fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<&TierCandidate>> {
        let candidates = self.candidates(tier);
        ensure!(
            candidates.len() < 2,
            t!(
                TIER_HAS_SEVERAL_CANDIDATES,
                tier = tier.label(),
                count = candidates.len()
            )
            .to_string()
        );
        Ok(candidates.first())
    }

    pub fn replace_sole_candidate(&mut self, tier: Tier, candidate: TierCandidate) {
        let candidates = match tier {
            Tier::Lead => return,
            Tier::Middle => &mut self.middle,
            Tier::Worker => &mut self.worker,
        };
        if let [sole] = candidates.as_mut_slice() {
            *sole = candidate;
        }
    }

    pub fn tier_below(&self, tier: Tier) -> Tier {
        if tier == Tier::Lead && !self.middle.is_empty() {
            Tier::Middle
        } else {
            Tier::Worker
        }
    }

    pub fn with_registered_harnesses(&self, registry: &Registry) -> anyhow::Result<Self> {
        Ok(Self {
            middle: registered(&self.middle, registry)?,
            worker: registered(&self.worker, registry)?,
            delegation_policy: self.delegation_policy,
        })
    }
}

fn registered(
    candidates: &[TierCandidate],
    registry: &Registry,
) -> anyhow::Result<Vec<TierCandidate>> {
    let usable: Vec<TierCandidate> = candidates
        .iter()
        .filter(|candidate| registry.harnesses.contains_key(&candidate.harness_id))
        .cloned()
        .collect();
    if usable.is_empty() && !candidates.is_empty() {
        let names: Vec<&str> = candidates
            .iter()
            .map(|candidate| candidate.harness_id.as_str())
            .collect();
        return Err(anyhow!(
            t!(NO_USABLE_CANDIDATE, harnesses = names.join(", ")).to_string()
        ));
    }
    Ok(usable)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FusionProfile {
    pub name: String,
    pub tier_mode: TierMode,
    pub lead_harness: String,
    pub lead_model: Option<String>,
    #[serde(default)]
    pub middle_candidates: Vec<TierCandidate>,
    #[serde(default)]
    pub worker_candidates: Vec<TierCandidate>,
    #[serde(default)]
    pub delegation_policy: DelegationPolicy,
}
