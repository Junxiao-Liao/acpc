use acpc_core::TierMode;
use acpc_protocol::orchestration::Tier;

use super::tiers_state::{CandidateSlot, TiersRow, TiersScreen};

impl TiersScreen {
    pub(super) fn focus_has_steps(&self) -> bool {
        match self.focused {
            TiersRow::TierEffort(slot) => !self.effort_options_for_candidate(slot).is_empty(),
            TiersRow::DefaultEffort(index) => !self.effort_options_for_default(index).is_empty(),
            row => row.has_steps(),
        }
    }

    pub(crate) fn rows(&self) -> Vec<TiersRow> {
        let mut rows = vec![TiersRow::Mode];
        if self.draft.tier_mode != TierMode::Solo {
            rows.extend([TiersRow::Delegation, TiersRow::DelegationTimeout]);
        }
        for tier in self.draft.active_tiers() {
            rows.extend(self.tier_rows(tier));
        }
        for index in 0..self.configured.len() {
            rows.extend(self.harness_default_rows(index));
        }
        rows
    }

    fn tier_rows(&self, tier: Tier) -> Vec<TiersRow> {
        let several = self.draft.has_several_candidates(tier);
        let mut rows = Vec::new();
        for index in 0..self.draft.candidates(tier).len() {
            let slot = CandidateSlot { tier, index };
            if several {
                rows.push(TiersRow::Candidate(slot));
            }
            if self.shows_details(slot) {
                rows.extend([
                    TiersRow::TierHarness(slot),
                    TiersRow::TierModel(slot),
                    TiersRow::TierEffort(slot),
                ]);
                if self.has_own_limit(slot) {
                    rows.push(TiersRow::CandidateLimit(slot));
                }
                if tier != Tier::Lead {
                    rows.push(TiersRow::Note(slot));
                }
                if several {
                    rows.push(TiersRow::RemoveCandidate(slot));
                }
            }
        }
        if tier != Tier::Lead {
            rows.push(TiersRow::AddCandidate(tier));
        }
        rows
    }

    fn harness_default_rows(&self, index: usize) -> Vec<TiersRow> {
        let mut rows = vec![TiersRow::HarnessDefaults(index)];
        let Some((id, _)) = self
            .configured
            .get(index)
            .filter(|_| self.shows_defaults(index))
        else {
            return rows;
        };
        rows.extend([
            TiersRow::DefaultModel(index),
            TiersRow::DefaultEffort(index),
        ]);
        if self.draft.uses_limits() {
            rows.push(TiersRow::HarnessLimit(index));
            rows.extend(self.draft.other_model_limits(id).map(TiersRow::OtherLimit));
        }
        rows.push(TiersRow::ProbeModels(index));
        rows
    }

    pub(crate) fn shows_details(&self, slot: CandidateSlot) -> bool {
        !self.draft.has_several_candidates(slot.tier)
            || self.opened == Some(TiersRow::Candidate(slot))
    }

    pub(crate) fn shows_defaults(&self, index: usize) -> bool {
        self.opened == Some(TiersRow::HarnessDefaults(index))
    }

    pub(crate) fn has_own_limit(&self, slot: CandidateSlot) -> bool {
        slot.tier != Tier::Lead && !self.draft.model(slot).is_empty()
    }

    pub(super) fn toggle_opened(&mut self, row: TiersRow) {
        self.opened = (self.opened != Some(row)).then_some(row);
        self.follow_focus = true;
    }

    pub(crate) fn clear_inactive_note_edit(&mut self) {
        if self
            .note_edit
            .as_ref()
            .is_some_and(|edit| self.focused != TiersRow::Note(edit.slot))
        {
            self.note_edit = None;
        }
    }

    pub(crate) fn move_focus(&mut self, delta: isize) {
        let rows = self.rows();
        let current = rows
            .iter()
            .position(|row| *row == self.focused)
            .unwrap_or_default();
        let next = current
            .saturating_add_signed(delta)
            .min(rows.len().saturating_sub(1));
        if let Some(row) = rows.get(next) {
            self.focused = *row;
        }
        self.clear_inactive_note_edit();
        self.follow_focus = true;
    }

    pub(crate) fn move_dropdown(&mut self, delta: isize) {
        let last = self.configured.len().saturating_sub(1);
        if let Some(dropdown) = self.dropdown.as_mut() {
            dropdown.selected = dropdown.selected.saturating_add_signed(delta).min(last);
        }
        self.follow_focus = true;
    }

    pub(crate) fn pick_dropdown_option(&mut self, index: usize) {
        if let Some(dropdown) = self.dropdown.take()
            && let Some((harness, _)) = self.configured.get(index).cloned()
        {
            self.set_candidate_harness(dropdown.slot, &harness);
        }
        self.follow_focus = true;
    }

    pub(crate) fn keep_focus_valid(&mut self) {
        if self
            .dropdown
            .is_some_and(|dropdown| self.draft.candidate(dropdown.slot).is_none())
        {
            self.dropdown = None;
        }
        if self.pending_remove.is_some_and(|slot| {
            !self.draft.has_several_candidates(slot.tier) || self.draft.candidate(slot).is_none()
        }) {
            self.pending_remove = None;
            self.status.clear();
        }
        if !self.rows().contains(&self.focused) {
            self.focused = TiersRow::Mode;
        }
        self.clear_inactive_note_edit();
        self.follow_focus = true;
    }
}
