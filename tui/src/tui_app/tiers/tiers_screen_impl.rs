use std::collections::BTreeMap;

use acpc_core::{
    DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, LocalSettings, TierCandidate, TierMode,
};
use acpc_protocol::capabilities::SessionConfigChoice;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use super::tiers_state::{CandidateSlot, HarnessDefaultDraft, TiersDraft, TiersRow, TiersScreen};
use crate::strings::tiers;
use crate::tui_app::background::SetupSnapshot;

impl TiersScreen {
    pub(crate) fn empty() -> Self {
        Self {
            loading: true,
            configured: Vec::new(),
            harness_models: BTreeMap::new(),
            harness_effort_options: BTreeMap::new(),
            harness_model_effort_options: BTreeMap::new(),
            harness_model_efforts: BTreeMap::new(),
            harness_current_effort: BTreeMap::new(),
            tier_preferences: BTreeMap::new(),
            draft: TiersDraft {
                tier_mode: TierMode::Solo,
                delegation_policy: DelegationPolicy::Flexible,
                delegation_timeout_secs: acpc_core::registry::default_delegation_timeout_secs(),
                lead: TierCandidate::new(""),
                middle: Vec::new(),
                worker: Vec::new(),
                concurrency_limits: Vec::new(),
                defaults: BTreeMap::new(),
            },
            saved_draft: None,
            focused: 0,
            dropdown: None,
            status: String::new(),
            status_is_error: false,
        }
    }

    pub(crate) fn from_snapshot(snapshot: SetupSnapshot, active_harness: &str) -> Self {
        let mut screen = Self::empty();
        if let Some(error) = snapshot.load_error.clone() {
            screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
            screen.status_is_error = true;
        }
        screen.apply_snapshot(snapshot, active_harness);
        screen
    }

    pub(crate) fn apply_snapshot(&mut self, snapshot: SetupSnapshot, active_harness: &str) {
        let adopt = self.loading && !self.dirty();
        self.loading = false;
        self.configured = snapshot.harnesses;
        self.harness_models = snapshot.harness_models;
        self.harness_effort_options = snapshot.harness_effort_options;
        self.harness_model_effort_options = snapshot.harness_model_effort_options;
        self.harness_model_efforts = snapshot.harness_model_efforts;
        self.harness_current_effort = snapshot.harness_current_effort;
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        if adopt {
            self.tier_preferences = snapshot.tier_preferences;
            self.adopt_settings(snapshot.settings, &names, active_harness);
        } else {
            let edited = std::mem::replace(&mut self.tier_preferences, snapshot.tier_preferences);
            self.tier_preferences.extend(edited);
            self.keep_draft_for_configured(snapshot.settings, &names, active_harness);
        }
        self.clamp_focus();
    }

    fn adopt_settings(&mut self, settings: LocalSettings, names: &[String], active_harness: &str) {
        self.draft.tier_mode = settings.tier_mode;
        self.draft.delegation_policy = settings.delegation_policy;
        self.draft.delegation_timeout_secs = settings.delegation_timeout_secs;
        let lead_harness =
            lead_harness_choice(names, active_harness, settings.lead_harness.clone());
        let lead = self.recalled_candidate(Tier::Lead, &lead_harness);
        let saved_model = settings
            .lead_model
            .filter(|_| settings.lead_harness.as_deref() == Some(lead_harness.as_str()));
        let lead_model = lead.model_id.clone().or(saved_model);
        self.draft.lead = lead.with_model(lead_model);
        self.draft.middle = settings.middle_candidates;
        self.draft.worker = settings.worker_candidates;
        self.draft.concurrency_limits = settings.concurrency_limits;
        self.draft.drop_unknown_harnesses(names);
        self.draft.defaults = self.saved_harness_defaults();
        self.saved_draft = Some(self.draft.clone());
        self.fill_active_tiers();
    }

    pub(crate) fn fill_active_tiers(&mut self) {
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        if self.draft.uses_tier(Tier::Worker) && self.draft.worker.is_empty() {
            let lead = &self.draft.lead.harness_id;
            let harness = names.iter().find(|id| *id != lead).or(names.first());
            self.draft.worker = harness
                .map(|id| self.recalled_candidate(Tier::Worker, id))
                .into_iter()
                .collect();
        }
        if self.draft.uses_tier(Tier::Middle) && self.draft.middle.is_empty() {
            self.draft.middle = self
                .draft
                .worker
                .first()
                .map(|worker| self.recalled_candidate(Tier::Middle, &worker.harness_id))
                .into_iter()
                .collect();
        }
    }

    pub(crate) fn set_candidate_harness(&mut self, slot: CandidateSlot, harness_id: &str) {
        if self.draft.harness(slot) == harness_id {
            return;
        }
        let recalled = self.recalled_candidate(slot.tier, harness_id);
        let Some(candidate) = self.draft.candidate_mut(slot) else {
            return;
        };
        let previous = std::mem::replace(
            candidate,
            TierCandidate {
                intelligence_rank: candidate.intelligence_rank,
                ..recalled
            },
        );
        let remembered = self
            .tier_preferences
            .entry((slot.tier, previous.harness_id))
            .or_default();
        remembered.model_id = previous.model_id;
        remembered.effort = previous.effort;
    }

    fn recalled_candidate(&self, tier: Tier, harness_id: &str) -> TierCandidate {
        let remembered = self
            .tier_preferences
            .get(&(tier, harness_id.to_owned()))
            .cloned()
            .unwrap_or_default();
        TierCandidate::new(harness_id)
            .with_model(remembered.model_id)
            .with_effort(remembered.effort)
    }

    fn saved_harness_defaults(&self) -> BTreeMap<String, HarnessDefaultDraft> {
        self.configured
            .iter()
            .map(|(id, harness)| {
                let model = harness.default_model().unwrap_or_default().to_owned();
                let effort = self
                    .harness_model_efforts
                    .get(id)
                    .and_then(|efforts| {
                        efforts
                            .get(&model)
                            .or_else(|| efforts.get(DEFAULT_MODEL_EFFORT_KEY))
                    })
                    .cloned()
                    .unwrap_or_default();
                (id.clone(), HarnessDefaultDraft { model, effort })
            })
            .collect()
    }

    fn keep_draft_for_configured(
        &mut self,
        settings: LocalSettings,
        names: &[String],
        active_harness: &str,
    ) {
        if !names.contains(&self.draft.lead.harness_id) {
            let lead = lead_harness_choice(names, active_harness, settings.lead_harness);
            self.set_candidate_harness(CandidateSlot::LEAD, &lead);
        }
        let saved_defaults = self.saved_harness_defaults();
        for draft in std::iter::once(&mut self.draft).chain(self.saved_draft.as_mut()) {
            draft.drop_unknown_harnesses(names);
            draft.defaults.retain(|id, _| names.contains(id));
            for (id, default) in &saved_defaults {
                draft
                    .defaults
                    .entry(id.clone())
                    .or_insert_with(|| default.clone());
            }
        }
        self.fill_active_tiers();
    }

    pub(crate) fn dirty(&self) -> bool {
        self.saved_draft
            .as_ref()
            .is_some_and(|saved| *saved != self.draft_to_save())
    }

    pub(crate) fn draft_to_save(&self) -> TiersDraft {
        let mut draft = self.draft.clone();
        for tier in [Tier::Middle, Tier::Worker] {
            let was_never_saved = self
                .saved_draft
                .as_ref()
                .is_none_or(|saved| saved.candidates(tier).is_empty());
            if was_never_saved && !draft.uses_tier(tier) {
                draft.replace_candidates(tier, Vec::new());
            }
        }
        draft
    }

    pub(crate) fn rows(&self) -> Vec<TiersRow> {
        let mut rows = vec![TiersRow::Mode];
        if self.draft.tier_mode != TierMode::Solo {
            rows.push(TiersRow::Delegation);
            rows.push(TiersRow::DelegationTimeout);
        }
        for tier in self.draft.active_tiers() {
            let slot = CandidateSlot::first(tier);
            rows.push(TiersRow::TierHarness(slot));
            rows.push(TiersRow::TierModel(slot));
            rows.push(TiersRow::TierEffort(slot));
        }
        for (index, (id, _)) in self.configured.iter().enumerate() {
            rows.push(TiersRow::DefaultModel(index));
            rows.push(TiersRow::DefaultEffort(index));
            if self.catalog_stale(id) {
                rows.push(TiersRow::ProbeModels(index));
            }
        }
        rows
    }

    pub(crate) fn catalog_stale(&self, harness_id: &str) -> bool {
        match self.harness_models.get(harness_id) {
            None => true,
            Some(models) => {
                models.is_empty()
                    || models
                        .iter()
                        .all(|model| model.id.eq_ignore_ascii_case("default"))
            }
        }
    }

    pub(crate) fn focused_row(&self) -> Option<TiersRow> {
        self.rows().get(self.focused).copied()
    }

    pub(crate) fn clamp_focus(&mut self) {
        self.clamp_focus_for();
        if let Some(dropdown) = self.dropdown.as_mut()
            && !self.draft.uses_tier(dropdown.slot.tier)
        {
            self.dropdown = None;
        }
    }

    pub(crate) fn clamp_focus_for(&mut self) {
        let count = self.rows().len().max(1);
        self.focused = self.focused.min(count.saturating_sub(1));
    }

    pub(crate) fn effort_options_for_candidate(
        &self,
        slot: CandidateSlot,
    ) -> Vec<SessionConfigChoice> {
        let harness_id = self.draft.harness(slot);
        let explicit = self.draft.model(slot);
        let model_id = if explicit.is_empty() {
            self.draft
                .defaults
                .get(harness_id)
                .map_or("", |default| default.model.as_str())
        } else {
            explicit
        };
        if !model_id.is_empty()
            && let Some(options) = self
                .harness_model_effort_options
                .get(harness_id)
                .and_then(|by_model| by_model.get(model_id))
            && !options.is_empty()
        {
            return options.clone();
        }
        self.harness_effort_options
            .get(harness_id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn effort_options_for_default(
        &self,
        harness_index: usize,
    ) -> Vec<SessionConfigChoice> {
        let Some((id, _)) = self.configured.get(harness_index) else {
            return Vec::new();
        };
        let model_id = self
            .draft
            .defaults
            .get(id)
            .map_or("", |default| default.model.as_str());
        if !model_id.is_empty()
            && let Some(options) = self
                .harness_model_effort_options
                .get(id)
                .and_then(|by_model| by_model.get(model_id))
            && !options.is_empty()
        {
            return options.clone();
        }
        self.harness_effort_options
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn consumer_warning_harnesses(&self) -> Vec<String> {
        let is_consumer = |id: &str| {
            self.configured
                .iter()
                .find(|(known, _)| known == id)
                .is_some_and(|(_, harness)| harness.consumer_subscription)
        };
        let mut flagged: Vec<String> = Vec::new();
        for tier in self.draft.active_tiers().filter(|tier| *tier != Tier::Lead) {
            for candidate in self.draft.candidates(tier) {
                let id = &candidate.harness_id;
                if is_consumer(id) && !flagged.contains(id) {
                    flagged.push(id.clone());
                }
            }
        }
        flagged
    }
}

fn lead_harness_choice(names: &[String], active: &str, saved: Option<String>) -> String {
    if names.iter().any(|name| name == active) {
        return active.to_owned();
    }
    saved
        .filter(|id| names.contains(id))
        .or_else(|| names.first().cloned())
        .unwrap_or_default()
}

pub(crate) fn step_cycle<T: Copy + PartialEq>(options: &[T], current: T, delta: isize) -> T {
    if options.is_empty() {
        return current;
    }
    let len = options.len() as isize;
    let index = options
        .iter()
        .position(|option| *option == current)
        .unwrap_or(0) as isize;
    let next = (index + delta).rem_euclid(len);
    options.get(next as usize).copied().unwrap_or(current)
}

pub(crate) fn step_delegation_timeout(current: u64, delta: isize) -> u64 {
    let current = current.clamp(1, acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS);
    let mut options = vec![
        60,
        300,
        600,
        900,
        1800,
        3600,
        7200,
        21600,
        acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS,
    ];
    if !options.contains(&current) {
        options.push(current);
        options.sort_unstable();
    }
    step_cycle(&options, current, delta)
}

pub(crate) fn mark_tiers_saved(
    state: &mut crate::tui_app::state::TuiState,
    apply: &crate::tui_app::input::FusionApply,
) {
    let screen = match state.overlay.overlay.as_mut() {
        Some(crate::tui_app::overlay_state::Overlay::Tiers(screen)) => Some(screen.as_mut()),
        Some(crate::tui_app::overlay_state::Overlay::ModelPicker(picker)) => {
            match picker.return_overlay.as_mut().map(Box::as_mut) {
                Some(crate::tui_app::overlay_state::Overlay::Tiers(screen)) => {
                    Some(screen.as_mut())
                }
                _ => None,
            }
        }
        _ => None,
    };
    let Some(screen) = screen else {
        return;
    };
    let has_new_edits = screen.dirty();
    let mut defaults = screen
        .saved_draft
        .take()
        .map_or_else(|| screen.draft.defaults.clone(), |saved| saved.defaults);
    defaults.extend(apply.harness_defaults.iter().map(|default| {
        (
            default.harness_id.clone(),
            HarnessDefaultDraft {
                model: default.model_id.clone().unwrap_or_default(),
                effort: default.effort.clone().unwrap_or_default(),
            },
        )
    }));
    let saved = TiersDraft::from_saved(&apply.setup, defaults);
    if !has_new_edits {
        screen.draft = saved.clone();
    }
    screen.saved_draft = Some(saved);
    screen.fill_active_tiers();
}
