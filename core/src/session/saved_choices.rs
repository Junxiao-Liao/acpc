use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use super::Session;
use super::strings::{SAVED_MODEL_UNAVAILABLE, SAVED_MODEL_UNAVAILABLE_UNNAMED};
use crate::failure::harness_was_lost;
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

impl SavedLeadChoices<'_> {
    pub async fn apply(&self, session: &mut Session) -> anyhow::Result<Option<String>> {
        self.apply_with_mode(session, None).await
    }

    pub async fn apply_with_mode(
        &self,
        session: &mut Session,
        mode_override: Option<&str>,
    ) -> anyhow::Result<Option<String>> {
        self.remember_offered_controls(session).await;
        let settings = self.store.load_settings().await.ok();
        let model_in_use = self
            .apply_model_and_effort(session, settings.as_ref())
            .await?;
        let approval_mode = mode_override
            .map(str::to_owned)
            .or_else(|| settings.map(|settings| settings.approval_mode));
        if let Some(mode) = approval_mode.filter(|mode| !mode.trim().is_empty()) {
            session.set_mode_or_manual_fallback(&mode).await?;
        }
        Ok(model_in_use)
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
    ) -> anyhow::Result<Option<String>> {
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
        let mut model = resolution.model_id;
        let mut effort = resolution.effort;
        if let Some(wanted) = model.clone()
            && session.controls().current_model.as_deref() != Some(&wanted)
            && let Err(error) = self.switch_model(session, &wanted).await
        {
            if self.model_id.is_some() || harness_was_lost(&error) {
                return Err(error);
            }
            session.add_notice(saved_model_notice(session, &wanted));
            model = None;
            effort = None;
        }
        let applied_effort = match effort.as_deref() {
            Some(level) => apply_thought_level_if_available(session, level).await,
            None => false,
        };
        if !applied_effort {
            restore_remembered_thought_level_for_tier(
                session,
                self.store,
                self.harness_id,
                model.as_deref(),
                Some(Tier::Lead),
            )
            .await;
        }
        Ok(session.controls().current_model.clone().or(model))
    }

    async fn switch_model(&self, session: &mut Session, model_id: &str) -> anyhow::Result<()> {
        session.set_model(model_id).await?;
        record_session_model_effort_options(session, self.store, self.harness_id).await;
        Ok(())
    }
}

fn saved_model_notice(session: &Session, missing: &str) -> String {
    match session.controls().current_model.as_deref() {
        Some(used) => t!(SAVED_MODEL_UNAVAILABLE, missing = missing, used = used),
        None => t!(SAVED_MODEL_UNAVAILABLE_UNNAMED, missing = missing),
    }
    .into_owned()
}
