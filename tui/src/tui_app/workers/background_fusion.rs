use std::path::PathBuf;

use acpc_core::{LiveSession, LocalEventStore, LocalSettings, TierSetup};
use acpc_protocol::capabilities::SessionControls;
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
    pub live: Option<LiveSession>,
    pub current_harness: String,
    pub current_model: Option<String>,
    pub local_cwd: PathBuf,
}

pub(crate) struct FusionOutcome {
    pub apply: FusionApply,
    pub saved_settings: LocalSettings,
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
        if let Some(outcome) = Box::pin(save_and_apply(&store, req, &cancel)).await {
            let _ = tx.send(BgResult::FusionApplied { op_id, outcome });
        }
    });
}

async fn save_and_apply(
    store: &LocalEventStore,
    request: FusionApplyRequest,
    cancel: &CancellationToken,
) -> Option<Result<Box<FusionOutcome>, String>> {
    let (previous, saved_settings) = match save_setup(store, &request.apply).await {
        Ok(saved) => saved,
        Err(error) => return Some(Err(error.to_string())),
    };
    let live_change = match &request.live {
        Some(live) => apply_to_live_session(store, live, &request, cancel).await,
        None => Ok(LiveSessionChange::default()),
    };
    match live_change {
        Ok(live_change) => Some(Ok(Box::new(FusionOutcome {
            apply: request.apply,
            saved_settings,
            switched_to: live_change.switched_to,
            controls: live_change.controls,
            model_error: live_change.model_error,
        }))),
        Err(error) => restored(store, previous, &error, cancel).await.map(Err),
    }
}

async fn save_setup(
    store: &LocalEventStore,
    apply: &FusionApply,
) -> anyhow::Result<(TierSetup, LocalSettings)> {
    let previous = store.load_tier_setup().await?;
    let settings = store
        .save_tier_setup(apply.setup.clone(), apply.harness_defaults.clone(), None)
        .await?;
    Ok((previous, settings))
}

async fn restored(
    store: &LocalEventStore,
    previous: TierSetup,
    error: &anyhow::Error,
    cancel: &CancellationToken,
) -> Option<String> {
    match store.save_tier_setup(previous, Vec::new(), None).await {
        Ok(_) if cancel.is_cancelled() => None,
        Ok(_) => Some(error.to_string()),
        Err(restore_error) => Some(
            t!(
                app::TIER_RESTORE_FAILED,
                error = error,
                restore_error = restore_error
            )
            .into_owned(),
        ),
    }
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
    let setup = &request.apply.setup;
    live.clear_orchestration_override().await;
    let switching_to = setup
        .lead_harness
        .as_deref()
        .filter(|lead| !lead.is_empty() && *lead != request.current_harness);
    if let Some(target) = switching_to {
        let cwd = request.local_cwd.clone();
        switch_live_harness(store, live, cwd, target, cancel).await?;
    }
    let mut model_error = None;
    if let Some(model_id) = setup.lead_model.as_deref()
        && (switching_to.is_some() || request.current_model.as_deref() != Some(model_id))
        && let Err(error) = live.set_model(model_id.to_owned()).await
    {
        model_error = Some(error.to_string());
    }
    if model_error.is_none()
        && let Some(effort) = setup.lead_effort.as_deref()
        && let Err(error) = live.set_thought_level(effort.to_owned()).await
    {
        model_error = Some(t!(app::EFFORT_APPLY_FAILED, error = error).into_owned());
    }
    Ok(LiveSessionChange {
        switched_to: switching_to.map(str::to_owned),
        controls: Some(live.controls().await),
        model_error,
    })
}
