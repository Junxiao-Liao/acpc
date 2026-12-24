use std::path::PathBuf;

use acpc_core::{
    ActiveOrchestration, DEFAULT_MODEL_EFFORT_KEY, LiveSession, LocalEventStore, LocalSettings,
};
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::orchestration::Tier;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::BgResult;
use crate::tui_app::input::FusionApply;

pub(crate) struct FusionApplyRequest {
    pub op_id: u64,
    pub apply: FusionApply,
    pub orchestration: Option<ActiveOrchestration>,
    pub settings_to_save: Option<LocalSettings>,
    pub live: Option<LiveSession>,
    pub current_harness: String,
    pub current_model: Option<String>,
    pub local_cwd: PathBuf,
}

pub(crate) struct FusionOutcome {
    pub apply: FusionApply,
    pub orchestration: Option<ActiveOrchestration>,
    pub saved_settings: Option<LocalSettings>,
    pub switched_to: Option<String>,
    pub controls: Option<SessionControls>,
    pub model_error: Option<String>,
}

pub(crate) fn spawn_apply_fusion(
    store: LocalEventStore,
    req: FusionApplyRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    let FusionApplyRequest {
        op_id,
        apply,
        orchestration,
        settings_to_save,
        live,
        current_harness,
        current_model,
        local_cwd,
    } = req;
    tokio::spawn(async move {
        let work = async move {
            let saved_settings = settings_to_save.clone();
            if let Some(settings) = settings_to_save {
                store.save_settings(&settings).await?;
            }
            store
                .set_tier_preferences(
                    Tier::Lead,
                    &apply.lead_harness,
                    apply.lead_model.as_deref(),
                    apply.lead_effort.as_deref(),
                    None,
                )
                .await?;
            if let Some(harness_id) = apply.middle_harness.as_deref() {
                store
                    .set_tier_preferences(
                        Tier::Middle,
                        harness_id,
                        apply.middle_model.as_deref(),
                        apply.middle_effort.as_deref(),
                        None,
                    )
                    .await?;
            }
            if let Some(harness_id) = apply.worker_harness.as_deref() {
                store
                    .set_tier_preferences(
                        Tier::Worker,
                        harness_id,
                        apply.worker_model.as_deref(),
                        apply.worker_effort.as_deref(),
                        None,
                    )
                    .await?;
            }
            for (harness_id, default_model, default_effort) in &apply.harness_defaults {
                store
                    .set_harness_default_model(harness_id, default_model.as_deref())
                    .await?;
                if let Some(effort) = default_effort.as_deref() {
                    let model = default_model
                        .as_deref()
                        .unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
                    if effort.trim().is_empty() {
                        store.clear_model_effort(harness_id, model).await?;
                    } else {
                        store.set_model_effort(harness_id, model, effort).await?;
                    }
                }
            }
            let mut switched_to = None;
            let mut controls = None;
            let mut model_error = None;
            if let Some(live) = live {
                live.clear_orchestration_override().await;
                let switching =
                    !apply.lead_harness.is_empty() && apply.lead_harness != current_harness;
                if switching {
                    let registry = std::sync::Arc::new(store.load_registry().await?);
                    live.switch_local_harness(registry, local_cwd, apply.lead_harness.clone())
                        .await?;
                    switched_to = Some(apply.lead_harness.clone());
                }
                if let Some(model_id) = apply.lead_model.as_deref() {
                    let should_set = switching || current_model.as_deref() != Some(model_id);
                    if should_set && let Err(error) = live.set_model(model_id.to_owned()).await {
                        model_error = Some(error.to_string());
                    }
                }
                if model_error.is_none()
                    && let Some(effort) = apply.lead_effort.as_deref()
                    && !effort.trim().is_empty()
                    && let Err(error) = live.set_thought_level(effort.to_owned()).await
                {
                    model_error = Some(t!(app::EFFORT_APPLY_FAILED, error = error).into_owned());
                }
                controls = Some(live.controls().await);
            }
            anyhow::Ok(Box::new(FusionOutcome {
                apply,
                orchestration,
                saved_settings,
                switched_to,
                controls,
                model_error,
            }))
        };
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(t!(app::TIER_UPDATE_CANCELLED).into_owned()),
            result = work => result.map_err(|error| error.to_string()),
        };
        let _ = tx.send(BgResult::FusionApplied { op_id, outcome });
    });
}
