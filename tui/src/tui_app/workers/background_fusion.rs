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
use crate::tui_app::session_ops::switch_live_harness;

pub(crate) struct FusionApplyRequest {
    pub op_id: u64,
    pub apply: FusionApply,
    pub orchestration: Option<ActiveOrchestration>,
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
    tokio::spawn(async move {
        let op_id = req.op_id;
        if let Some(outcome) = Box::pin(apply_or_restore(&store, req, &cancel)).await {
            let _ = tx.send(BgResult::FusionApplied { op_id, outcome });
        }
    });
}

async fn apply_or_restore(
    store: &LocalEventStore,
    request: FusionApplyRequest,
    cancel: &CancellationToken,
) -> Option<Result<Box<FusionOutcome>, String>> {
    let previous_settings = match store.load_settings().await {
        Ok(settings) => settings,
        Err(error) => return Some(Err(error.to_string())),
    };
    let error = match apply_fusion(store, request, cancel).await {
        Ok(outcome) => return Some(Ok(outcome)),
        Err(error) => error,
    };
    match restore_tiers(store, previous_settings).await {
        Ok(()) if cancel.is_cancelled() => None,
        Ok(()) => Some(Err(error.to_string())),
        Err(restore_error) => Some(Err(t!(
            app::TIER_RESTORE_FAILED,
            error = error,
            restore_error = restore_error
        )
        .into_owned())),
    }
}

async fn restore_tiers(store: &LocalEventStore, previous: LocalSettings) -> anyhow::Result<()> {
    let current = store.load_settings().await?;
    store
        .save_settings(&LocalSettings {
            tier_mode: previous.tier_mode,
            lead_harness: previous.lead_harness,
            lead_model: previous.lead_model,
            middle_harness: previous.middle_harness,
            middle_model: previous.middle_model,
            worker_harness: previous.worker_harness,
            worker_model: previous.worker_model,
            delegation_policy: previous.delegation_policy,
            delegation_timeout_secs: previous.delegation_timeout_secs,
            allow_automated_workers: previous.allow_automated_workers,
            ..current
        })
        .await
}

async fn apply_fusion(
    store: &LocalEventStore,
    request: FusionApplyRequest,
    cancel: &CancellationToken,
) -> anyhow::Result<Box<FusionOutcome>> {
    let settings = settings_with_tiers(store.load_settings().await?, &request.apply);
    store.save_settings(&settings).await?;
    save_tier_preferences(store, &request.apply).await?;
    save_harness_defaults(store, &request.apply).await?;
    let live_change = match &request.live {
        Some(live) => apply_to_live_session(store, live, &request, cancel).await?,
        None => LiveSessionChange::default(),
    };
    Ok(Box::new(FusionOutcome {
        apply: request.apply,
        orchestration: request.orchestration,
        saved_settings: Some(settings),
        switched_to: live_change.switched_to,
        controls: live_change.controls,
        model_error: live_change.model_error,
    }))
}

fn settings_with_tiers(saved: LocalSettings, apply: &FusionApply) -> LocalSettings {
    LocalSettings {
        tier_mode: apply.tier_mode,
        lead_harness: Some(apply.lead_harness.clone()),
        lead_model: apply.lead_model.clone(),
        middle_harness: apply.middle_harness.clone(),
        middle_model: apply.middle_model.clone(),
        worker_harness: apply.worker_harness.clone(),
        worker_model: apply.worker_model.clone(),
        delegation_policy: apply.delegation_policy,
        delegation_timeout_secs: apply.delegation_timeout_secs,
        allow_automated_workers: apply.allow_automated_workers,
        ..saved
    }
}

async fn save_tier_preferences(store: &LocalEventStore, apply: &FusionApply) -> anyhow::Result<()> {
    let tiers = [
        (
            Tier::Lead,
            Some(&apply.lead_harness),
            &apply.lead_model,
            &apply.lead_effort,
        ),
        (
            Tier::Middle,
            apply.middle_harness.as_ref(),
            &apply.middle_model,
            &apply.middle_effort,
        ),
        (
            Tier::Worker,
            apply.worker_harness.as_ref(),
            &apply.worker_model,
            &apply.worker_effort,
        ),
    ];
    for (tier, harness_id, model, effort) in tiers {
        if let Some(harness_id) = harness_id {
            store
                .set_tier_preferences(tier, harness_id, model.as_deref(), effort.as_deref(), None)
                .await?;
        }
    }
    Ok(())
}

async fn save_harness_defaults(store: &LocalEventStore, apply: &FusionApply) -> anyhow::Result<()> {
    for (harness_id, default_model, default_effort) in &apply.harness_defaults {
        store
            .set_harness_default_model(harness_id, default_model.as_deref())
            .await?;
        let Some(effort) = default_effort.as_deref() else {
            continue;
        };
        let model = default_model.as_deref().unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
        if effort.trim().is_empty() {
            store.clear_model_effort(harness_id, model).await?;
        } else {
            store.set_model_effort(harness_id, model, effort).await?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct LiveSessionChange {
    switched_to: Option<String>,
    controls: Option<SessionControls>,
    model_error: Option<String>,
}

async fn apply_to_live_session(
    store: &LocalEventStore,
    live: &LiveSession,
    request: &FusionApplyRequest,
    cancel: &CancellationToken,
) -> anyhow::Result<LiveSessionChange> {
    let apply = &request.apply;
    live.clear_orchestration_override().await;
    let switching = !apply.lead_harness.is_empty() && apply.lead_harness != request.current_harness;
    if switching {
        let cwd = request.local_cwd.clone();
        switch_live_harness(store, live, cwd, &apply.lead_harness, cancel).await?;
    }
    let mut model_error = None;
    if let Some(model_id) = apply.lead_model.as_deref()
        && (switching || request.current_model.as_deref() != Some(model_id))
        && let Err(error) = live.set_model(model_id.to_owned()).await
    {
        model_error = Some(error.to_string());
    }
    if model_error.is_none()
        && let Some(effort) = apply.lead_effort.as_deref()
        && !effort.trim().is_empty()
        && let Err(error) = live.set_thought_level(effort.to_owned()).await
    {
        model_error = Some(t!(app::EFFORT_APPLY_FAILED, error = error).into_owned());
    }
    Ok(LiveSessionChange {
        switched_to: switching.then(|| apply.lead_harness.clone()),
        controls: Some(live.controls().await),
        model_error,
    })
}
