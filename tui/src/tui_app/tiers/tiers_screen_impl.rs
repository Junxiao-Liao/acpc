use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, LocalSettings, TierMode};
use acpc_protocol::capabilities::SessionConfigChoice;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use super::tiers_state::{HarnessDefaultDraft, TiersDraft, TiersRow, TiersScreen};
use crate::strings::tiers;
use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::non_empty;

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
                lead_harness: String::new(),
                lead_model: String::new(),
                lead_effort: String::new(),
                middle_harness: String::new(),
                middle_model: String::new(),
                middle_effort: String::new(),
                worker_harness: String::new(),
                worker_model: String::new(),
                worker_effort: String::new(),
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
        self.draft.lead_harness =
            lead_harness_choice(names, active_harness, settings.lead_harness.clone());
        self.draft.worker_harness = worker_harness_choice(
            names,
            &self.draft.lead_harness,
            settings.worker_harness.clone(),
        );
        self.draft.middle_harness = settings
            .middle_harness
            .clone()
            .filter(|id| names.contains(id))
            .unwrap_or_else(|| self.draft.worker_harness.clone());
        for (tier, saved_harness, saved_model) in [
            (Tier::Lead, settings.lead_harness, settings.lead_model),
            (Tier::Middle, settings.middle_harness, settings.middle_model),
            (Tier::Worker, settings.worker_harness, settings.worker_model),
        ] {
            self.recall_tier_preference(tier);
            if self.draft.model(tier).is_empty()
                && saved_harness.as_deref() == Some(self.draft.harness(tier))
            {
                self.draft.set_model(tier, saved_model.unwrap_or_default());
            }
        }
        self.draft.defaults = self.saved_harness_defaults();
        self.saved_draft = Some(self.draft.clone());
    }

    pub(crate) fn set_tier_harness(&mut self, tier: Tier, harness_id: String) {
        if self.draft.harness(tier) == harness_id {
            return;
        }
        self.remember_tier_preference(tier);
        self.draft.set_harness(tier, harness_id);
        self.recall_tier_preference(tier);
    }

    fn remember_tier_preference(&mut self, tier: Tier) {
        let preference = self
            .tier_preferences
            .entry((tier, self.draft.harness(tier).to_owned()))
            .or_default();
        preference.model_id = non_empty(self.draft.model(tier));
        preference.effort = non_empty(self.draft.effort(tier));
    }

    fn recall_tier_preference(&mut self, tier: Tier) {
        let preference = self
            .tier_preferences
            .get(&(tier, self.draft.harness(tier).to_owned()))
            .cloned()
            .unwrap_or_default();
        self.draft
            .set_model(tier, preference.model_id.unwrap_or_default());
        self.draft
            .set_effort(tier, preference.effort.unwrap_or_default());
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
        if !names.contains(&self.draft.lead_harness) {
            let lead = lead_harness_choice(names, active_harness, settings.lead_harness);
            self.set_tier_harness(Tier::Lead, lead);
        }
        if !names.contains(&self.draft.worker_harness) {
            let worker =
                worker_harness_choice(names, &self.draft.lead_harness, settings.worker_harness);
            self.set_tier_harness(Tier::Worker, worker);
        }
        if !names.contains(&self.draft.middle_harness) {
            self.set_tier_harness(Tier::Middle, self.draft.worker_harness.clone());
        }
        let saved_defaults = self.saved_harness_defaults();
        for draft in std::iter::once(&mut self.draft).chain(self.saved_draft.as_mut()) {
            draft.defaults.retain(|id, _| names.contains(id));
            for (id, default) in &saved_defaults {
                draft
                    .defaults
                    .entry(id.clone())
                    .or_insert_with(|| default.clone());
            }
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        match &self.saved_draft {
            Some(saved) => *saved != self.draft,
            None => false,
        }
    }

    pub(crate) fn rows(&self) -> Vec<TiersRow> {
        let mut rows = vec![TiersRow::Mode];
        if self.draft.tier_mode != TierMode::Solo {
            rows.push(TiersRow::Delegation);
            rows.push(TiersRow::DelegationTimeout);
        }
        for tier in self.draft.active_tiers() {
            rows.push(TiersRow::TierHarness(tier));
            rows.push(TiersRow::TierModel(tier));
            rows.push(TiersRow::TierEffort(tier));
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
            && !self.draft.active_tiers().contains(&dropdown.tier)
        {
            self.dropdown = None;
        }
    }

    pub(crate) fn clamp_focus_for(&mut self) {
        let count = self.rows().len().max(1);
        self.focused = self.focused.min(count.saturating_sub(1));
    }

    pub(crate) fn effort_options_for_tier(&self, tier: Tier) -> Vec<SessionConfigChoice> {
        let harness_id = self.draft.harness(tier);
        let explicit = self.draft.model(tier);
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
        if self.draft.tier_mode == TierMode::Solo {
            return Vec::new();
        }
        let mut flagged = Vec::new();
        let is_consumer = |id: &str| {
            self.configured
                .iter()
                .find(|(hid, _)| hid == id)
                .is_some_and(|(_, harness)| harness.consumer_subscription)
        };
        if self.draft.tier_mode == TierMode::ThreeTier && is_consumer(&self.draft.middle_harness) {
            flagged.push(self.draft.middle_harness.clone());
        }
        if is_consumer(&self.draft.worker_harness) && !flagged.contains(&self.draft.worker_harness)
        {
            flagged.push(self.draft.worker_harness.clone());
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

fn worker_harness_choice(names: &[String], lead: &str, saved: Option<String>) -> String {
    saved
        .filter(|id| names.contains(id))
        .or_else(|| names.iter().find(|id| *id != lead).cloned())
        .unwrap_or_else(|| lead.to_owned())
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
    let mut baseline = screen
        .saved_draft
        .take()
        .unwrap_or_else(|| screen.draft.clone());
    baseline.tier_mode = apply.tier_mode;
    baseline.delegation_policy = apply.delegation_policy;
    baseline.delegation_timeout_secs = apply.delegation_timeout_secs;
    baseline.lead_harness = apply.lead_harness.clone();
    baseline.lead_model = apply.lead_model.clone().unwrap_or_default();
    baseline.lead_effort = apply.lead_effort.clone().unwrap_or_default();
    if apply.middle_harness.is_some() {
        baseline.middle_harness = apply.middle_harness.clone().unwrap_or_default();
        baseline.middle_model = apply.middle_model.clone().unwrap_or_default();
        baseline.middle_effort = apply.middle_effort.clone().unwrap_or_default();
    }
    if apply.worker_harness.is_some() {
        baseline.worker_harness = apply.worker_harness.clone().unwrap_or_default();
        baseline.worker_model = apply.worker_model.clone().unwrap_or_default();
        baseline.worker_effort = apply.worker_effort.clone().unwrap_or_default();
    }
    for (id, model, effort) in &apply.harness_defaults {
        let entry = baseline
            .defaults
            .entry(id.clone())
            .or_insert_with(|| HarnessDefaultDraft {
                model: String::new(),
                effort: String::new(),
            });
        entry.model = model.clone().unwrap_or_default();
        entry.effort = effort.clone().unwrap_or_default();
    }
    if !has_new_edits {
        screen.draft = baseline.clone();
    }
    screen.saved_draft = Some(baseline);
}
