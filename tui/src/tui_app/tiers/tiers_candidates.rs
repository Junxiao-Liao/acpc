use acpc_core::{ConcurrencyLimit, MAX_INTELLIGENCE, TierCandidate};
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use super::tiers_screen_impl::step_number;
use super::tiers_state::{CandidateSlot, TiersDraft, TiersRow, TiersScreen};
use crate::strings::tiers;

impl TiersDraft {
    pub(crate) fn candidate(&self, slot: CandidateSlot) -> Option<&TierCandidate> {
        self.candidates(slot.tier).get(slot.index)
    }

    pub(crate) fn has_several_candidates(&self, tier: Tier) -> bool {
        self.candidates(tier).len() > 1
    }

    pub(crate) fn repeats_earlier_candidate(&self, slot: CandidateSlot) -> bool {
        self.candidate(slot).is_some_and(|candidate| {
            self.candidates(slot.tier)
                .iter()
                .take(slot.index)
                .any(|earlier| earlier.runs_same_composition_as(candidate))
        })
    }

    pub(super) fn drop_repeated_candidates(&mut self, tier: Tier) {
        let kept = self
            .candidates(tier)
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                !self.repeats_earlier_candidate(CandidateSlot {
                    tier,
                    index: *index,
                })
            })
            .map(|(_, candidate)| candidate.clone())
            .collect();
        self.replace_candidates(tier, kept);
    }

    pub(crate) fn limit(&self, harness_id: &str, model_id: Option<&str>) -> u32 {
        self.concurrency_limits
            .iter()
            .find(|limit| limit.harness_id == harness_id && limit.model_id.as_deref() == model_id)
            .map_or(0, |limit| limit.max_concurrent)
    }

    fn set_limit(&mut self, harness_id: &str, model_id: Option<&str>, max_concurrent: u32) {
        let known = self
            .concurrency_limits
            .iter_mut()
            .find(|limit| limit.harness_id == harness_id && limit.model_id.as_deref() == model_id);
        match known {
            Some(limit) => limit.max_concurrent = max_concurrent,
            None => self.concurrency_limits.push(ConcurrencyLimit {
                harness_id: harness_id.to_owned(),
                model_id: model_id.map(str::to_owned),
                max_concurrent,
            }),
        }
    }

    pub(super) fn step_limit(&mut self, harness_id: &str, model_id: Option<&str>, delta: isize) {
        let options = (0..=8).chain([10, 12, 16, 24, 32, 48, 64]).collect();
        let current = self.limit(harness_id, model_id);
        let next = step_number(options, u64::from(current), delta);
        self.set_limit(
            harness_id,
            model_id,
            u32::try_from(next).unwrap_or(u32::MAX),
        );
    }

    pub(super) fn step_intelligence(&mut self, slot: CandidateSlot, delta: isize) {
        if let Some(candidate) = self.candidate_mut(slot) {
            let options = (1..=u64::from(MAX_INTELLIGENCE)).collect();
            let next = step_number(options, u64::from(candidate.intelligence), delta);
            candidate.intelligence = u8::try_from(next).unwrap_or(MAX_INTELLIGENCE);
        }
    }

    fn is_shown_with_a_candidate(&self, limit: &ConcurrencyLimit) -> bool {
        self.active_tiers()
            .filter(|tier| *tier != Tier::Lead)
            .flat_map(|tier| self.candidates(tier))
            .any(|candidate| {
                candidate.harness_id == limit.harness_id && candidate.model_id == limit.model_id
            })
    }

    pub(super) fn other_model_limits<'a>(
        &'a self,
        harness_id: &'a str,
    ) -> impl Iterator<Item = usize> + 'a {
        self.concurrency_limits
            .iter()
            .enumerate()
            .filter(move |(_, limit)| {
                limit.harness_id == harness_id
                    && limit.model_id.is_some()
                    && !self.is_shown_with_a_candidate(limit)
            })
            .map(|(index, _)| index)
    }
}

impl TiersScreen {
    pub(crate) fn add_candidate(&mut self, tier: Tier) {
        let Some(candidate) = self.unused_candidate(tier) else {
            return;
        };
        let mut candidates = self.draft.candidates(tier).to_vec();
        let slot = CandidateSlot {
            tier,
            index: candidates.len(),
        };
        candidates.push(candidate);
        self.draft.replace_candidates(tier, candidates);
        self.opened = Some(TiersRow::Candidate(slot));
        self.focused = TiersRow::TierHarness(slot);
        self.follow_focus = true;
    }

    pub(crate) fn removable_candidate_slot(&self, row: TiersRow) -> Option<CandidateSlot> {
        match row {
            TiersRow::Candidate(slot) | TiersRow::RemoveCandidate(slot)
                if self.draft.has_several_candidates(slot.tier)
                    && self.draft.candidate(slot).is_some() =>
            {
                Some(slot)
            }
            _ => None,
        }
    }

    pub(crate) fn request_remove_candidate(&mut self, slot: CandidateSlot) {
        if !self.draft.has_several_candidates(slot.tier) {
            return;
        }
        let Some(candidate) = self.draft.candidate(slot) else {
            return;
        };
        self.status = t!(
            tiers::CONFIRM_REMOVE_CANDIDATE,
            candidate = candidate.name()
        )
        .into_owned();
        self.status_is_error = true;
        self.pending_remove = Some(slot);
    }

    pub(crate) fn can_reset_model(&self, row: TiersRow) -> bool {
        match row {
            TiersRow::TierModel(slot) => !self.draft.model(slot).is_empty(),
            TiersRow::DefaultModel(index) => self
                .configured
                .get(index)
                .and_then(|(id, _)| self.draft.defaults.get(id))
                .is_some_and(|default| !default.model.is_empty()),
            _ => false,
        }
    }

    pub(crate) fn reset_model_to_default(&mut self, row: TiersRow) -> bool {
        match row {
            TiersRow::TierModel(slot) => {
                if let Some(candidate) = self.draft.candidate_mut(slot)
                    && candidate.model_id.take().is_some()
                {
                    return true;
                }
                false
            }
            TiersRow::DefaultModel(index) => {
                if let Some((id, _)) = self.configured.get(index)
                    && let Some(default) = self.draft.defaults.get_mut(id)
                    && !default.model.is_empty()
                {
                    default.model.clear();
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub(crate) fn remove_candidate(&mut self, slot: CandidateSlot) {
        let mut candidates = self.draft.candidates(slot.tier).to_vec();
        if candidates.len() < 2 || slot.index >= candidates.len() {
            return;
        }
        candidates.remove(slot.index);
        let neighbour = CandidateSlot {
            tier: slot.tier,
            index: slot.index.min(candidates.len() - 1),
        };
        self.draft.replace_candidates(slot.tier, candidates);
        self.opened = None;
        self.focused = if self.draft.has_several_candidates(slot.tier) {
            TiersRow::Candidate(neighbour)
        } else {
            TiersRow::TierHarness(neighbour)
        };
        self.follow_focus = true;
    }

    fn unused_candidate(&self, tier: Tier) -> Option<TierCandidate> {
        let taken = self.draft.candidates(tier);
        let harnesses = || self.configured.iter().map(|(id, _)| id);
        let remembered = harnesses()
            .filter(|id| !taken.iter().any(|candidate| candidate.harness_id == **id))
            .map(|id| self.recalled_candidate(tier, id));
        let without_model = harnesses().map(TierCandidate::new);
        let with_model = harnesses().flat_map(|id| {
            self.harness_models
                .get(id)
                .into_iter()
                .flatten()
                .filter(|model| !model.id.eq_ignore_ascii_case("default"))
                .map(move |model| TierCandidate::new(id).with_model(Some(model.id.clone())))
        });
        remembered
            .chain(without_model)
            .chain(with_model)
            .find(|candidate| {
                !taken
                    .iter()
                    .any(|known| known.runs_same_composition_as(candidate))
            })
            .or_else(|| harnesses().next().map(TierCandidate::new))
    }

    pub(crate) fn unlimited_consumer_harnesses(&self) -> Vec<String> {
        let mut flagged: Vec<String> = Vec::new();
        for tier in self.draft.active_tiers().filter(|tier| *tier != Tier::Lead) {
            for candidate in self.draft.candidates(tier) {
                let id = &candidate.harness_id;
                let is_consumer = self
                    .configured
                    .iter()
                    .any(|(known, harness)| known == id && harness.consumer_subscription);
                if is_consumer && self.draft.limit(id, None) == 0 && !flagged.contains(id) {
                    flagged.push(id.clone());
                }
            }
        }
        flagged
    }
}
