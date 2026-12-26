use acpc_core::TierPreferenceValues;
use acpc_protocol::orchestration::Tier;

use crate::tui_app::background::SetupSnapshot;

impl SetupSnapshot {
    pub(crate) fn lead_harness(&self) -> Option<&str> {
        let is_configured = |id: &&str| self.harnesses.iter().any(|(known, _)| known == id);
        let first_configured = || self.harnesses.first().map(|(id, _)| id.as_str());
        self.settings
            .lead_harness
            .as_deref()
            .filter(is_configured)
            .or_else(first_configured)
    }

    pub(crate) fn lead_model(&self, harness: &str) -> Option<&str> {
        let is_lead = self.settings.lead_harness.as_deref() == Some(harness);
        let remembered = self
            .lead_preference(harness)
            .and_then(|preference| preference.model_id.as_deref());
        let saved = self.settings.lead_model.as_deref().filter(|_| is_lead);
        let configured = self.harnesses.iter().find(|(id, _)| id == harness);
        let harness_default = configured.and_then(|(_, harness)| harness.default_model());
        [remembered, saved, harness_default]
            .into_iter()
            .flatten()
            .find(|model| !model.is_empty())
    }

    pub(crate) fn lead_effort(&self, harness: &str) -> Option<&str> {
        self.lead_preference(harness)?
            .effort
            .as_deref()
            .filter(|effort| !effort.is_empty())
    }

    fn lead_preference(&self, harness: &str) -> Option<&TierPreferenceValues> {
        self.tier_preferences.get(&(Tier::Lead, harness.to_owned()))
    }
}
