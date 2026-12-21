use std::collections::BTreeMap;

use acpc_core::{DelegationPolicy, LocalSettings, RegistryAgentCandidate, TierMode};
use acpc_protocol::orchestration::Tier;

use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::overlay_state::{HarnessPane, SetupScreen, SetupStep, TierDraft, TierRow};
use crate::tui_app::text_input::TextInput;

impl SetupScreen {
    pub fn from_snapshot(
        snapshot: SetupSnapshot,
        first_run: bool,
        step: SetupStep,
        active_harness: &str,
        active_model: Option<&str>,
    ) -> Self {
        let mut screen = Self {
            first_run,
            step,
            loading: true,
            configured: Vec::new(),
            harness_models: BTreeMap::new(),
            harness_effort_options: BTreeMap::new(),
            harness_model_effort_options: BTreeMap::new(),
            harness_model_efforts: BTreeMap::new(),
            harness_current_effort: BTreeMap::new(),
            registry_agents: Vec::new(),
            registry_synced_at_ms: None,
            active_pane: HarnessPane::Configured,
            left_selected: 0,
            left_scroll: 0,
            right_selected: 0,
            right_scroll: 0,
            filter: TextInput::default(),
            filtering: false,
            form: None,
            pending_consent: None,
            pending_delete: None,
            tier_mode: TierMode::Solo,
            delegation_policy: DelegationPolicy::Flexible,
            lead_harness: String::new(),
            lead_model: String::new(),
            lead_effort: String::new(),
            middle_harness: String::new(),
            middle_model: String::new(),
            middle_effort: String::new(),
            worker_harness: String::new(),
            worker_model: String::new(),
            worker_effort: String::new(),
            tier_focused: 0,
            tier_dropdown: None,
            saved_draft: None,
            pending_discard: false,
            model_selected: 0,
            model_scroll: 0,
            status: String::new(),
            status_is_error: false,
        };
        if let Some(error) = snapshot.load_error.clone() {
            screen.status = format!("Setup data load failed: {error}");
            screen.status_is_error = true;
        }
        screen.apply_snapshot(snapshot, active_harness, active_model);
        screen.first_run = screen.configured.is_empty();
        screen
    }

    pub fn apply_snapshot(
        &mut self,
        snapshot: SetupSnapshot,
        active_harness: &str,
        active_model: Option<&str>,
    ) {
        let adopt_tier_values = self.loading;
        self.loading = false;
        self.configured = snapshot.harnesses;
        self.first_run = self.configured.is_empty();
        self.harness_models = snapshot.harness_models;
        self.harness_effort_options = snapshot.harness_effort_options;
        self.harness_model_effort_options = snapshot.harness_model_effort_options;
        self.harness_model_efforts = snapshot.harness_model_efforts;
        self.harness_current_effort = snapshot.harness_current_effort;
        self.registry_agents = snapshot.catalog.agents;
        self.registry_synced_at_ms = snapshot.catalog.synced_at_ms;
        let names: Vec<String> = self.configured.iter().map(|(id, _)| id.clone()).collect();
        let fallback = names.first().cloned().unwrap_or_default();
        let tier_preferences = snapshot.tier_preferences;
        let settings: LocalSettings = snapshot.settings;
        if adopt_tier_values {
            self.tier_mode = settings.tier_mode;
            self.delegation_policy = settings.delegation_policy;
            self.pending_discard = false;
            self.lead_harness =
                if !active_harness.is_empty() && names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            self.worker_harness = settings
                .worker_harness
                .filter(|id| names.contains(id))
                .or_else(|| names.iter().find(|id| *id != &self.lead_harness).cloned())
                .unwrap_or_else(|| self.lead_harness.clone());
            self.middle_harness = settings
                .middle_harness
                .filter(|id| names.contains(id))
                .unwrap_or_else(|| self.worker_harness.clone());
            let lead_preference = tier_preferences.get(&(Tier::Lead, self.lead_harness.clone()));
            let middle_preference =
                tier_preferences.get(&(Tier::Middle, self.middle_harness.clone()));
            let worker_preference =
                tier_preferences.get(&(Tier::Worker, self.worker_harness.clone()));
            self.lead_model = lead_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.lead_model)
                .or_else(|| active_model.map(str::to_owned))
                .unwrap_or_default();
            self.lead_effort = lead_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.middle_model = middle_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.middle_model)
                .unwrap_or_default();
            self.middle_effort = middle_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
            self.worker_model = worker_preference
                .and_then(|preference| preference.model_id.clone())
                .or(settings.worker_model)
                .unwrap_or_default();
            self.worker_effort = worker_preference
                .and_then(|preference| preference.effort.clone())
                .unwrap_or_default();
        } else {
            if !names.contains(&self.lead_harness) {
                self.lead_harness = if names.iter().any(|n| n == active_harness) {
                    active_harness.to_owned()
                } else {
                    settings
                        .lead_harness
                        .filter(|id| names.contains(id))
                        .unwrap_or_else(|| fallback.clone())
                };
            }
            if !names.contains(&self.worker_harness) {
                self.worker_harness = settings
                    .worker_harness
                    .filter(|id| names.contains(id))
                    .or_else(|| names.iter().find(|id| *id != &self.lead_harness).cloned())
                    .unwrap_or_else(|| self.lead_harness.clone());
            }
            if !names.contains(&self.middle_harness) {
                self.middle_harness = self.worker_harness.clone();
            }
        }
        if adopt_tier_values {
            self.saved_draft = Some(self.tier_draft());
        }
        self.clamp_selections();
    }

    pub fn tier_draft(&self) -> TierDraft {
        TierDraft {
            tier_mode: self.tier_mode,
            delegation_policy: self.delegation_policy,
            lead_harness: self.lead_harness.clone(),
            lead_model: self.lead_model.clone(),
            lead_effort: self.lead_effort.clone(),
            middle_harness: self.middle_harness.clone(),
            middle_model: self.middle_model.clone(),
            middle_effort: self.middle_effort.clone(),
            worker_harness: self.worker_harness.clone(),
            worker_model: self.worker_model.clone(),
            worker_effort: self.worker_effort.clone(),
        }
    }

    pub fn tiers_dirty(&self) -> bool {
        match &self.saved_draft {
            Some(saved) => *saved != self.tier_draft(),
            None => false,
        }
    }

    pub fn clamp_selections(&mut self) {
        let left_total = 2 + self.configured.len();
        self.left_selected = self.left_selected.min(left_total.saturating_sub(1));
        let reg_len = self.filtered_registry().len();
        self.right_selected = self.right_selected.min(reg_len.saturating_sub(1));
        let tier_rows = self.tier_rows();
        self.tier_focused = self.tier_focused.min(tier_rows.len().saturating_sub(1));
        let model_len = self.model_rows_count();
        self.model_selected = self.model_selected.min(model_len.saturating_sub(1));
        self.model_scroll = self.model_scroll.min(model_len.saturating_sub(1));
        if let Some(mut dd) = self.tier_dropdown {
            if self.configured.is_empty() || !tier_rows.contains(&dd.row) {
                self.tier_dropdown = None;
            } else {
                dd.selected = dd.selected.min(self.configured.len().saturating_sub(1));
                self.tier_dropdown = Some(dd);
            }
        }
    }

    pub fn filtered_registry(&self) -> Vec<&RegistryAgentCandidate> {
        let query = self.filter.value().trim().to_ascii_lowercase();
        self.registry_agents
            .iter()
            .filter(|agent| !self.configured.iter().any(|(id, _)| id == &agent.id))
            .filter(|agent| {
                query.is_empty()
                    || agent.id.to_ascii_lowercase().contains(&query)
                    || agent.name.to_ascii_lowercase().contains(&query)
                    || agent.description.to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn tier_rows(&self) -> Vec<TierRow> {
        let mut rows = vec![TierRow::Mode, TierRow::LeadHarness];
        if self.tier_mode == TierMode::ThreeTier {
            rows.push(TierRow::MiddleHarness);
        }
        if self.tier_mode != TierMode::Solo {
            rows.push(TierRow::WorkerHarness);
        }
        rows.push(TierRow::DelegationPolicy);
        rows.push(TierRow::SaveDefaults);
        if !self.first_run {
            rows.push(TierRow::ApplySession);
        }
        rows
    }

    pub fn harness_for_tier_row(&self, row: TierRow) -> Option<&str> {
        match row {
            TierRow::LeadHarness => Some(&self.lead_harness),
            TierRow::MiddleHarness => Some(&self.middle_harness),
            TierRow::WorkerHarness => Some(&self.worker_harness),
            _ => None,
        }
    }

    pub fn set_harness_for_tier_row(&mut self, row: TierRow, value: String) {
        match row {
            TierRow::LeadHarness => self.lead_harness = value,
            TierRow::MiddleHarness => self.middle_harness = value,
            TierRow::WorkerHarness => self.worker_harness = value,
            _ => {}
        }
    }

    pub fn model_rows_count(&self) -> usize {
        let tier_slots = match self.tier_mode {
            TierMode::Solo => 1,
            TierMode::TwoTier => 2,
            TierMode::ThreeTier => 3,
        };
        let tiers = if self.configured.is_empty() {
            0
        } else {
            tier_slots
        };
        self.configured.len() + tiers
    }

    pub fn consumer_warning_harnesses(&self) -> Vec<String> {
        if self.tier_mode == TierMode::Solo {
            return Vec::new();
        }
        let mut flagged = Vec::new();
        let is_consumer = |id: &str| {
            self.configured
                .iter()
                .find(|(hid, _)| hid == id)
                .is_some_and(|(_, h)| h.consumer_subscription)
        };
        if self.tier_mode == TierMode::ThreeTier && is_consumer(&self.middle_harness) {
            flagged.push(self.middle_harness.clone());
        }
        if is_consumer(&self.worker_harness) && !flagged.contains(&self.worker_harness) {
            flagged.push(self.worker_harness.clone());
        }
        flagged
    }
}
