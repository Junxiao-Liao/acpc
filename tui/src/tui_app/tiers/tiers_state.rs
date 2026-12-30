pub(crate) use super::tiers_screen_impl::{mark_tiers_saved, step_cycle, step_delegation_timeout};
use std::collections::BTreeMap;

use acpc_core::{
    ConcurrencyLimit, DelegationPolicy, Harness, TierCandidate, TierMode, TierPreferenceValues,
    TierSetup,
};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::orchestration::Tier;

use crate::tui_app::text_input::TextInput;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct CandidateSlot {
    pub tier: Tier,
    pub index: usize,
}

impl CandidateSlot {
    pub(crate) const LEAD: Self = Self::first(Tier::Lead);

    pub(crate) const fn first(tier: Tier) -> Self {
        Self { tier, index: 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TiersRow {
    Mode,
    Delegation,
    DelegationTimeout,
    Candidate(CandidateSlot),
    TierHarness(CandidateSlot),
    TierModel(CandidateSlot),
    TierEffort(CandidateSlot),
    CandidateLimit(CandidateSlot),
    Note(CandidateSlot),
    RemoveCandidate(CandidateSlot),
    AddCandidate(Tier),
    HarnessDefaults(usize),
    DefaultModel(usize),
    DefaultEffort(usize),
    HarnessLimit(usize),
    OtherLimit(usize),
    ProbeModels(usize),
}

impl TiersRow {
    pub(super) fn has_steps(self) -> bool {
        !matches!(
            self,
            Self::TierModel(_)
                | Self::Note(_)
                | Self::RemoveCandidate(_)
                | Self::AddCandidate(_)
                | Self::HarnessDefaults(_)
                | Self::DefaultModel(_)
                | Self::ProbeModels(_)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct HarnessDropdown {
    pub slot: CandidateSlot,
    pub selected: usize,
}

#[derive(Clone)]
pub(crate) struct NoteEdit {
    pub slot: CandidateSlot,
    pub input: TextInput,
    pub before: Option<String>,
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
    pub include_session_brief: bool,
    pub lead: TierCandidate,
    pub middle: Vec<TierCandidate>,
    pub worker: Vec<TierCandidate>,
    pub concurrency_limits: Vec<ConcurrencyLimit>,
    pub defaults: BTreeMap<String, HarnessDefaultDraft>,
}

impl TiersDraft {
    pub(crate) fn from_saved(
        setup: &TierSetup,
        defaults: BTreeMap<String, HarnessDefaultDraft>,
    ) -> Self {
        Self {
            tier_mode: setup.tier_mode,
            delegation_policy: setup.delegation_policy,
            delegation_timeout_secs: setup.delegation_timeout_secs,
            include_session_brief: setup.delegation_include_session_brief,
            lead: TierCandidate::new(setup.lead_harness.clone().unwrap_or_default())
                .with_model(setup.lead_model.clone())
                .with_effort(setup.lead_effort.clone()),
            middle: setup.middle_candidates.clone(),
            worker: setup.worker_candidates.clone(),
            concurrency_limits: setup.concurrency_limits.clone(),
            defaults,
        }
    }

    pub(crate) fn setup(&self) -> TierSetup {
        TierSetup {
            tier_mode: self.tier_mode,
            lead_harness: Some(self.lead.harness_id.clone()),
            lead_model: self.lead.model_id.clone(),
            lead_effort: self.lead.effort.clone(),
            middle_candidates: self.middle.clone(),
            worker_candidates: self.worker.clone(),
            concurrency_limits: self.concurrency_limits.clone(),
            delegation_policy: self.delegation_policy,
            delegation_timeout_secs: self.delegation_timeout_secs,
            delegation_include_session_brief: self.include_session_brief,
            allow_automated_workers: self.tier_mode != TierMode::Solo,
        }
    }

    pub(crate) fn drop_unknown_harnesses(&mut self, names: &[String]) {
        self.middle
            .retain(|candidate| names.contains(&candidate.harness_id));
        self.worker
            .retain(|candidate| names.contains(&candidate.harness_id));
        self.concurrency_limits
            .retain(|limit| names.contains(&limit.harness_id));
    }

    pub(crate) fn candidates(&self, tier: Tier) -> &[TierCandidate] {
        match tier {
            Tier::Lead => std::slice::from_ref(&self.lead),
            Tier::Middle => &self.middle,
            Tier::Worker => &self.worker,
        }
    }

    pub(crate) fn replace_candidates(&mut self, tier: Tier, candidates: Vec<TierCandidate>) {
        match tier {
            Tier::Lead => {
                if let Some(lead) = candidates.into_iter().next() {
                    self.lead = lead;
                }
            }
            Tier::Middle => self.middle = candidates,
            Tier::Worker => self.worker = candidates,
        }
    }

    pub(crate) fn candidate_mut(&mut self, slot: CandidateSlot) -> Option<&mut TierCandidate> {
        match slot.tier {
            Tier::Lead => Some(&mut self.lead),
            Tier::Middle => self.middle.get_mut(slot.index),
            Tier::Worker => self.worker.get_mut(slot.index),
        }
    }

    pub(crate) fn harness(&self, slot: CandidateSlot) -> &str {
        self.candidates(slot.tier)
            .get(slot.index)
            .map_or("", |candidate| candidate.harness_id.as_str())
    }

    pub(crate) fn model(&self, slot: CandidateSlot) -> &str {
        self.candidates(slot.tier)
            .get(slot.index)
            .and_then(|candidate| candidate.model_id.as_deref())
            .unwrap_or_default()
    }

    pub(crate) fn effort(&self, slot: CandidateSlot) -> &str {
        self.candidates(slot.tier)
            .get(slot.index)
            .and_then(|candidate| candidate.effort.as_deref())
            .unwrap_or_default()
    }

    pub(crate) fn uses_tier(&self, tier: Tier) -> bool {
        match tier {
            Tier::Lead => true,
            Tier::Middle => self.tier_mode == TierMode::ThreeTier,
            Tier::Worker => self.tier_mode != TierMode::Solo,
        }
    }

    pub(crate) fn uses_limits(&self) -> bool {
        self.uses_tier(Tier::Worker)
    }

    pub(crate) fn active_tiers(&self) -> impl Iterator<Item = Tier> + '_ {
        [Tier::Lead, Tier::Middle, Tier::Worker]
            .into_iter()
            .filter(|tier| self.uses_tier(*tier))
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
    pub refused_draft: Option<TiersDraft>,
    pub focused: TiersRow,
    pub opened: Option<TiersRow>,
    pub dropdown: Option<HarnessDropdown>,
    pub note_edit: Option<NoteEdit>,
    pub pending_remove: Option<CandidateSlot>,
    pub scroll: usize,
    pub follow_focus: bool,
    pub status: String,
    pub status_is_error: bool,
}
