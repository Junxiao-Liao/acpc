pub(crate) use super::tiers_screen_impl::{mark_tiers_saved, step_cycle, step_delegation_timeout};
use std::collections::BTreeMap;

use acpc_core::{DelegationPolicy, Harness, TierMode, TierPreferenceValues};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::orchestration::Tier;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TiersRow {
    Mode,
    Delegation,
    DelegationTimeout,
    TierHarness(Tier),
    TierModel(Tier),
    TierEffort(Tier),
    DefaultModel(usize),
    DefaultEffort(usize),
    ProbeModels(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct HarnessDropdown {
    pub tier: Tier,
    pub selected: usize,
    pub scroll: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct HarnessDefaultDraft {
    pub model: String,
    pub effort: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TiersDraft {
    pub tier_mode: TierMode,
    pub delegation_policy: DelegationPolicy,
    pub delegation_timeout_secs: u64,
    pub lead_harness: String,
    pub lead_model: String,
    pub lead_effort: String,
    pub middle_harness: String,
    pub middle_model: String,
    pub middle_effort: String,
    pub worker_harness: String,
    pub worker_model: String,
    pub worker_effort: String,
    pub defaults: BTreeMap<String, HarnessDefaultDraft>,
}

impl TiersDraft {
    pub(crate) fn harness(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_harness,
            Tier::Middle => &self.middle_harness,
            Tier::Worker => &self.worker_harness,
        }
    }

    pub(crate) fn model(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_model,
            Tier::Middle => &self.middle_model,
            Tier::Worker => &self.worker_model,
        }
    }

    pub(crate) fn effort(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_effort,
            Tier::Middle => &self.middle_effort,
            Tier::Worker => &self.worker_effort,
        }
    }

    pub(crate) fn set_harness(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_harness = value,
            Tier::Middle => self.middle_harness = value,
            Tier::Worker => self.worker_harness = value,
        }
    }

    pub(crate) fn set_model(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_model = value,
            Tier::Middle => self.middle_model = value,
            Tier::Worker => self.worker_model = value,
        }
    }

    pub(crate) fn set_effort(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_effort = value,
            Tier::Middle => self.middle_effort = value,
            Tier::Worker => self.worker_effort = value,
        }
    }

    pub(crate) fn active_tiers(&self) -> Vec<Tier> {
        let mut tiers = vec![Tier::Lead];
        if self.tier_mode == TierMode::ThreeTier {
            tiers.push(Tier::Middle);
        }
        if self.tier_mode != TierMode::Solo {
            tiers.push(Tier::Worker);
        }
        tiers
    }
}

#[derive(Clone)]
pub(crate) struct TiersScreen {
    pub loading: bool,
    pub configured: Vec<(String, Harness)>,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_model_effort_options: BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    pub harness_model_efforts: BTreeMap<String, BTreeMap<String, String>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub tier_preferences: BTreeMap<(Tier, String), TierPreferenceValues>,
    pub draft: TiersDraft,
    pub saved_draft: Option<TiersDraft>,
    pub focused: usize,
    pub dropdown: Option<HarnessDropdown>,
    pub status: String,
    pub status_is_error: bool,
}
