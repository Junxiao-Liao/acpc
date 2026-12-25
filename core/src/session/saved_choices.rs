use acpc_protocol::orchestration::Tier;

use super::Session;
use crate::local_events::LocalEventStore;
use crate::model_effort::{
    apply_thought_level_if_available, record_session_model_effort_options,
    restore_remembered_thought_level_for_tier,
};
use crate::registry::{Harness, LocalSettings, Registry};
use crate::tier_preferences::{clear_placeholder_default_model, resolve_lead_model};

pub struct SavedLeadChoices<'a> {
    pub store: &'a LocalEventStore,
    pub registry: &'a Registry,
    pub harness: &'a Harness,
    pub harness_id: &'a str,
    pub model_id: Option<&'a str>,
}

pub struct AppliedLeadChoices {
    pub requested_model: Option<String>,
    pub refused_model: Option<anyhow::Error>,
}

impl SavedLeadChoices<'_> {
    pub async fn apply(&self, session: &mut Session) -> anyhow::Result<AppliedLeadChoices> {
        self.remember_offered_controls(session).await;
        let settings = self.store.load_settings().await.ok();
        let applied = self
            .apply_model_and_effort(session, settings.as_ref())
            .await;
        let approval_mode = settings.map(|settings| settings.approval_mode);
        if let Some(mode) = approval_mode.filter(|mode| !mode.trim().is_empty()) {
            session.set_mode_or_manual_fallback(&mode).await?;
        }
        Ok(applied)
    }

    async fn remember_offered_controls(&self, session: &Session) {
        let controls = session.controls();
        if !controls.models.is_empty() {
            let _ = self
                .store
                .replace_harness_models(self.harness_id, controls.models.clone())
                .await;
            clear_placeholder_default_model(
                self.store,
                self.harness_id,
                self.harness.default_model.as_deref(),
                &controls.models,
                controls.current_model.as_deref(),
            )
            .await;
        }
        record_session_model_effort_options(session, self.store, self.harness_id).await;
    }

    async fn apply_model_and_effort(
        &self,
        session: &mut Session,
        settings: Option<&LocalSettings>,
    ) -> AppliedLeadChoices {
        let saved_model =
            settings.and_then(|settings| settings.lead_model_for(self.harness_id, self.registry));
        let resolution = resolve_lead_model(
            self.store,
            self.harness,
            self.harness_id,
            self.model_id,
            saved_model,
        )
        .await;
        let requested_model = resolution.model_id;
        let refused_model = match requested_model.as_deref() {
            Some(model_id) if session.controls().current_model.as_deref() != Some(model_id) => {
                self.switch_model(session, model_id).await.err()
            }
            _ => None,
        };
        let applied_effort = match resolution.effort.as_deref() {
            Some(level) => apply_thought_level_if_available(session, level).await,
            None => false,
        };
        if !applied_effort {
            restore_remembered_thought_level_for_tier(
                session,
                self.store,
                self.harness_id,
                requested_model.as_deref(),
                Some(Tier::Lead),
            )
            .await;
        }
        AppliedLeadChoices {
            requested_model,
            refused_model,
        }
    }

    async fn switch_model(&self, session: &mut Session, model_id: &str) -> anyhow::Result<()> {
        session.set_model(model_id).await?;
        record_session_model_effort_options(session, self.store, self.harness_id).await;
        Ok(())
    }
}
