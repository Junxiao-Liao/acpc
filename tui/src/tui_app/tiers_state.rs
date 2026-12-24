use std::collections::BTreeMap;

use acpc_core::{DEFAULT_MODEL_EFFORT_KEY, DelegationPolicy, Harness, TierMode};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::orchestration::Tier;

use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::background::SetupSnapshot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TiersSection {
    Topology,
    Assignments,
    Defaults,
    Actions,
}

impl TiersSection {
    pub const ALL: &'static [TiersSection] = &[
        Self::Topology,
        Self::Assignments,
        Self::Defaults,
        Self::Actions,
    ];

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TiersRow {
    Mode,
    Delegation,
    DelegationTimeout,
    TierHarness(Tier),
    TierModel(Tier),
    TierEffort(Tier),
    DefaultModel(usize),
    DefaultEffort(usize),
    ProbeModels(usize),
    Save,
    SaveApply,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HarnessDropdown {
    pub tier: Tier,
    pub selected: usize,
    pub scroll: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub struct HarnessDefaultDraft {
    pub model: String,
    pub effort: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TiersDraft {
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
    pub fn harness(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_harness,
            Tier::Middle => &self.middle_harness,
            Tier::Worker => &self.worker_harness,
        }
    }

    pub fn model(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_model,
            Tier::Middle => &self.middle_model,
            Tier::Worker => &self.worker_model,
        }
    }

    pub fn effort(&self, tier: Tier) -> &str {
        match tier {
            Tier::Lead => &self.lead_effort,
            Tier::Middle => &self.middle_effort,
            Tier::Worker => &self.worker_effort,
        }
    }

    pub fn set_harness(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_harness = value,
            Tier::Middle => self.middle_harness = value,
            Tier::Worker => self.worker_harness = value,
        }
    }

    pub fn set_model(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_model = value,
            Tier::Middle => self.middle_model = value,
            Tier::Worker => self.worker_model = value,
        }
    }

    pub fn set_effort(&mut self, tier: Tier, value: String) {
        match tier {
            Tier::Lead => self.lead_effort = value,
            Tier::Middle => self.middle_effort = value,
            Tier::Worker => self.worker_effort = value,
        }
    }

    pub fn active_tiers(&self) -> Vec<Tier> {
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
pub struct TiersScreen {
    pub loading: bool,
    pub configured: Vec<(String, Harness)>,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_model_effort_options: BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    pub harness_model_efforts: BTreeMap<String, BTreeMap<String, String>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub draft: TiersDraft,
    pub saved_draft: Option<TiersDraft>,
    pub section: TiersSection,
    pub focused: usize,
    pub dropdown: Option<HarnessDropdown>,
    pub pending_discard: bool,
    pub status: String,
    pub status_is_error: bool,
}

impl TiersScreen {
    pub fn empty() -> Self {
        Self {
            loading: true,
            configured: Vec::new(),
            harness_models: BTreeMap::new(),
            harness_effort_options: BTreeMap::new(),
            harness_model_effort_options: BTreeMap::new(),
            harness_model_efforts: BTreeMap::new(),
            harness_current_effort: BTreeMap::new(),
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
            section: TiersSection::Topology,
            focused: 0,
            dropdown: None,
            pending_discard: false,
            status: String::new(),
            status_is_error: false,
        }
    }

    pub fn from_snapshot(snapshot: SetupSnapshot, active_harness: &str) -> Self {
        let mut screen = Self::empty();
        if let Some(error) = snapshot.load_error.clone() {
            screen.status = t!(tiers::CONFIG_LOAD_FAILED, error = error).into_owned();
            screen.status_is_error = true;
        }
        screen.apply_snapshot(snapshot, active_harness);
        screen
    }

    pub fn apply_snapshot(&mut self, snapshot: SetupSnapshot, active_harness: &str) {
        let adopt = self.loading && !self.dirty();
        self.loading = false;
        self.configured = snapshot.harnesses;
        self.harness_models = snapshot.harness_models;
        self.harness_effort_options = snapshot.harness_effort_options;
        self.harness_model_effort_options = snapshot.harness_model_effort_options;
        self.harness_model_efforts = snapshot.harness_model_efforts;
        self.harness_current_effort = snapshot.harness_current_effort;
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        let fallback = names.first().cloned().unwrap_or_default();
        let tier_preferences = snapshot.tier_preferences;
        let settings = snapshot.settings;
        if adopt {
            self.draft.tier_mode = settings.tier_mode;
            self.draft.delegation_policy = settings.delegation_policy;
            self.draft.delegation_timeout_secs = settings.delegation_timeout_secs;
            self.draft.lead_harness =
                if !active_harness.is_empty() && names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            self.draft.worker_harness = settings
                .worker_harness
                .filter(|id| names.contains(id))
                .or_else(|| {
                    names
                        .iter()
                        .find(|id| *id != &self.draft.lead_harness)
                        .cloned()
                })
                .unwrap_or_else(|| self.draft.lead_harness.clone());
            self.draft.middle_harness = settings
                .middle_harness
                .filter(|id| names.contains(id))
                .unwrap_or_else(|| self.draft.worker_harness.clone());
            let lead_preference =
                tier_preferences.get(&(Tier::Lead, self.draft.lead_harness.clone()));
            let middle_preference =
                tier_preferences.get(&(Tier::Middle, self.draft.middle_harness.clone()));
            let worker_preference =
                tier_preferences.get(&(Tier::Worker, self.draft.worker_harness.clone()));
            self.draft.lead_model = lead_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.lead_model)
                .unwrap_or_default();
            self.draft.lead_effort = lead_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.draft.middle_model = middle_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.middle_model)
                .unwrap_or_default();
            self.draft.middle_effort = middle_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.draft.worker_model = worker_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.worker_model)
                .unwrap_or_default();
            self.draft.worker_effort = worker_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.draft.defaults = self
                .configured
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
                .collect();
            self.saved_draft = Some(self.draft.clone());
        } else {
            if !names.contains(&self.draft.lead_harness) {
                self.draft.lead_harness = if names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            }
            if !names.contains(&self.draft.worker_harness) {
                self.draft.worker_harness = settings
                    .worker_harness
                    .filter(|id| names.contains(id))
                    .or_else(|| {
                        names
                            .iter()
                            .find(|id| *id != &self.draft.lead_harness)
                            .cloned()
                    })
                    .unwrap_or_else(|| self.draft.lead_harness.clone());
            }
            if !names.contains(&self.draft.middle_harness) {
                self.draft.middle_harness = self.draft.worker_harness.clone();
            }
            let configured: std::collections::BTreeSet<String> = names.iter().cloned().collect();
            self.draft.defaults.retain(|id, _| configured.contains(id));
            for (id, harness) in &self.configured {
                self.draft
                    .defaults
                    .entry(id.clone())
                    .or_insert_with(|| HarnessDefaultDraft {
                        model: harness.default_model().unwrap_or_default().to_owned(),
                        effort: String::new(),
                    });
            }
        }
        self.clamp_focus();
    }

    pub fn dirty(&self) -> bool {
        match &self.saved_draft {
            Some(saved) => *saved != self.draft,
            None => false,
        }
    }

    pub fn rows(&self, section: TiersSection, has_live: bool) -> Vec<TiersRow> {
        match section {
            TiersSection::Topology => {
                let mut rows = vec![TiersRow::Mode];
                if self.draft.tier_mode != TierMode::Solo {
                    rows.push(TiersRow::Delegation);
                    rows.push(TiersRow::DelegationTimeout);
                }
                rows
            }
            TiersSection::Assignments => {
                let mut rows = Vec::new();
                for tier in self.draft.active_tiers() {
                    rows.push(TiersRow::TierHarness(tier));
                    rows.push(TiersRow::TierModel(tier));
                    rows.push(TiersRow::TierEffort(tier));
                }
                rows
            }
            TiersSection::Defaults => {
                let mut rows = Vec::new();
                for (index, (id, _)) in self.configured.iter().enumerate() {
                    rows.push(TiersRow::DefaultModel(index));
                    rows.push(TiersRow::DefaultEffort(index));
                    if self.catalog_stale(id) {
                        rows.push(TiersRow::ProbeModels(index));
                    }
                }
                rows
            }
            TiersSection::Actions => {
                let mut rows = vec![TiersRow::Save];
                if has_live {
                    rows.push(TiersRow::SaveApply);
                }
                rows
            }
        }
    }

    pub fn catalog_stale(&self, harness_id: &str) -> bool {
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

    pub fn focused_row(&self, has_live: bool) -> Option<TiersRow> {
        self.rows(self.section, has_live).get(self.focused).copied()
    }

    pub fn clamp_focus(&mut self) {
        self.clamp_focus_for(true);
        if let Some(dropdown) = self.dropdown.as_mut()
            && !self.draft.active_tiers().contains(&dropdown.tier)
        {
            self.dropdown = None;
        }
    }

    pub fn clamp_focus_for(&mut self, has_live: bool) {
        let count = self.rows(self.section, has_live).len().max(1);
        self.focused = self.focused.min(count.saturating_sub(1));
    }

    pub fn effort_options_for_tier(&self, tier: Tier) -> Vec<SessionConfigChoice> {
        let harness_id = self.draft.harness(tier);
        let explicit = self.draft.model(tier);
        let model_id = if explicit.is_empty() {
            self.draft
                .defaults
                .get(harness_id)
                .map(|default| default.model.as_str())
                .unwrap_or("")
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

    pub fn effort_options_for_default(&self, harness_index: usize) -> Vec<SessionConfigChoice> {
        let Some((id, _)) = self.configured.get(harness_index) else {
            return Vec::new();
        };
        let model_id = self
            .draft
            .defaults
            .get(id)
            .map(|default| default.model.as_str())
            .unwrap_or("");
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

    pub fn consumer_warning_harnesses(&self) -> Vec<String> {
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

pub fn step_cycle<T: Copy + PartialEq>(options: &[T], current: T, delta: isize) -> T {
    if options.is_empty() {
        return current;
    }
    let len = options.len() as isize;
    let index = options
        .iter()
        .position(|option| *option == current)
        .unwrap_or(0) as isize;
    let next = (index + delta).rem_euclid(len);
    options[next as usize]
}

pub fn step_delegation_timeout(current: u64, delta: isize) -> u64 {
    let current = current.clamp(
        1,
        acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS,
    );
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

pub fn mark_tiers_saved(
    state: &mut crate::tui_app::state::TuiState,
    apply: &crate::tui_app::input::FusionApply,
) {
    let screen = match state.overlay.as_mut() {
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
    screen.saved_draft = Some(baseline);
    screen.pending_discard = false;
}
