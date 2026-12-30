use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, LocalSettings, TierCandidate};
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
            draft: TiersDraft::from_saved(
                &LocalSettings::default().tier_setup(None),
                BTreeMap::new(),
            ),
            saved_draft: None,
            refused_draft: None,
            focused: TiersRow::Mode,
            opened: None,
            dropdown: None,
            note_edit: None,
            pending_remove: None,
            scroll: 0,
            follow_focus: true,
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
        self.keep_focus_valid();
    }

    fn adopt_settings(&mut self, settings: LocalSettings, names: &[String], active_harness: &str) {
        self.draft.tier_mode = settings.tier_mode;
        self.draft.delegation_policy = settings.delegation_policy;
        self.draft.delegation_timeout_secs = settings.delegation_timeout_secs;
        self.draft.include_session_brief = settings.delegation_include_session_brief;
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
            let harness = names
                .iter()
                .find(|id| *id != lead)
                .or_else(|| names.first());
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
        let changed = recalled.with_standing_of(candidate);
        let previous = std::mem::replace(candidate, changed);
        let remembered = self
            .tier_preferences
            .entry((slot.tier, previous.harness_id))
            .or_default();
        remembered.model_id = previous.model_id;
        remembered.effort = previous.effort;
    }

    pub(super) fn recalled_candidate(&self, tier: Tier, harness_id: &str) -> TierCandidate {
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
        let previous_saved = self
            .saved_draft
            .as_ref()
            .map(|saved| saved.defaults.clone())
            .unwrap_or_default();
        self.draft.drop_unknown_harnesses(names);
        self.draft.defaults.retain(|id, _| names.contains(id));
        if let Some(saved) = self.saved_draft.as_mut() {
            saved.drop_unknown_harnesses(names);
            saved.defaults.retain(|id, _| names.contains(id));
        }
        for (id, default) in &saved_defaults {
            let unedited = self.draft.defaults.get(id) == previous_saved.get(id);
            if unedited {
                self.draft.defaults.insert(id.clone(), default.clone());
            } else {
                self.draft
                    .defaults
                    .entry(id.clone())
                    .or_insert_with(|| default.clone());
            }
            if let Some(saved) = self.saved_draft.as_mut() {
                saved.defaults.insert(id.clone(), default.clone());
            }
        }
        self.fill_active_tiers();
    }

    pub(crate) fn dirty(&self) -> bool {
        self.saved_draft
            .as_ref()
            .is_some_and(|saved| *saved != self.draft_to_save())
    }

    pub(crate) fn has_edits_to_apply(&self) -> bool {
        self.dirty() && self.refused_draft.as_ref() != Some(&self.draft)
    }

    pub(crate) fn show_refusal(&mut self, error: String) {
        self.refused_draft = Some(self.draft.clone());
        self.status = error;
        self.status_is_error = true;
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
            draft.drop_repeated_candidates(tier);
        }
        draft
            .concurrency_limits
            .retain(|limit| limit.max_concurrent > 0);
        draft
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

pub(crate) fn step_number(mut options: Vec<u64>, current: u64, delta: isize) -> u64 {
    if options.is_empty() {
        return current;
    }
    if !options.contains(&current) {
        options.push(current);
        options.sort_unstable();
    }
    let index = options
        .iter()
        .position(|option| *option == current)
        .unwrap_or(0);
    let next = index
        .saturating_add_signed(delta)
        .min(options.len().saturating_sub(1));
    options.get(next).copied().unwrap_or(current)
}

pub(crate) fn step_delegation_timeout(current: u64, delta: isize) -> u64 {
    let longest = acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS;
    step_number(
        vec![0, 60, 300, 600, 900, 1800, 3600, 7200, 21600, longest],
        current.min(longest),
        delta,
    )
}

pub(crate) fn mark_tiers_saved(
    state: &mut crate::tui_app::state::TuiState,
    apply: &crate::tui_app::input::FusionApply,
) {
    let screen = match state.overlay.overlay.as_mut() {
        Some(crate::tui_app::overlay_state::Overlay::Setup(setup)) => Some(&mut setup.tiers),
        Some(crate::tui_app::overlay_state::Overlay::ModelPicker(picker)) => {
            match picker.return_overlay.as_mut().map(Box::as_mut) {
                Some(crate::tui_app::overlay_state::Overlay::Setup(setup)) => {
                    Some(&mut setup.tiers)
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
