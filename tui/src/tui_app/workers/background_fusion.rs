use std::path::PathBuf;

use acpc_core::{LiveSession, LocalEventStore, LocalSettings, SettingChange, TierSetup};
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
    pub quitting: CancellationToken,
}

pub(crate) struct FusionOutcome {
    pub apply: FusionApply,
    pub saved_settings: LocalSettings,
    pub switched_to: Option<String>,
    pub controls: Option<SessionControls>,
    pub model_error: Option<String>,
    pub applies_next_turn: bool,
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
    mut request: FusionApplyRequest,
    cancel: &CancellationToken,
) -> Option<Result<Box<FusionOutcome>, String>> {
    if let Some(opened) = request.apply.opened_setup.take() {
        let stored = match store.load_tier_setup().await {
            Ok(stored) => stored,
            Err(error) => return Some(Err(error.to_string())),
        };
        request.apply.setup = request.apply.setup.with_untouched_parts_of(&opened, stored);
    }
    let live_change = match &request.live {
        Some(live) => {
            let change = change_live_session(store, live, &request, cancel);
            match Box::pin(request.quitting.run_until_cancelled(change)).await {
                Some(change) => match change? {
                    Ok(change) => change,
                    Err(error) => return Some(Err(error)),
                },
                None => LiveSessionChange::default(),
            }
        }
        None => LiveSessionChange::default(),
    };
    let FusionApply {
        setup,
        harness_defaults,
        ..
    } = request.apply.clone();
    Some(
        store
            .save_tier_setup(setup, harness_defaults, None)
            .await
            .map(|saved_settings| {
                Box::new(FusionOutcome {
                    apply: request.apply,
                    saved_settings,
                    switched_to: live_change.switched_to,
                    controls: live_change.controls,
                    model_error: live_change.model_error,
                    applies_next_turn: live_change.applies_next_turn,
                })
            })
            .map_err(|error| error.to_string()),
    )
}

async fn change_live_session(
    store: &LocalEventStore,
    live: &LiveSession,
    request: &FusionApplyRequest,
    cancel: &CancellationToken,
) -> Option<Result<LiveSessionChange, String>> {
    let previous = match store.load_tier_setup().await {
        Ok(previous) => previous,
        Err(error) => return Some(Err(error.to_string())),
    };
    let setup = request.apply.setup.clone();
    if let Err(error) = store.save_tier_setup(setup, Vec::new(), None).await {
        return Some(Err(error.to_string()));
    }
    let previous_override = live.clear_orchestration_override().await;
    match apply_to_live_session(store, live, request, cancel).await {
        Ok(change) => Some(Ok(change)),
        Err(error) => {
            if previous_override.is_some() {
                live.set_orchestration_override(previous_override).await;
            }
            restored(store, previous, &error, cancel).await.map(Err)
        }
    }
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
    applies_next_turn: bool,
}

async fn apply_to_live_session(
    store: &LocalEventStore,
    live: &LiveSession,
    request: &FusionApplyRequest,
    cancel: &CancellationToken,
) -> anyhow::Result<LiveSessionChange> {
    let setup = &request.apply.setup;
    let switching_to = setup
        .lead_harness
        .as_deref()
        .filter(|lead| !lead.is_empty() && *lead != request.current_harness);
    let mut changes = Vec::new();
    if let Some(target) = switching_to {
        let cwd = request.local_cwd.clone();
        changes.push(switch_live_harness(store, live, cwd, target, cancel).await?);
    }
    let switched_to = switching_to.filter(|_| changes == [SettingChange::InEffect]);
    let edited_default = request
        .apply
        .harness_defaults
        .iter()
        .find(|defaults| switching_to == Some(defaults.harness_id.as_str()));
    let lead_model = setup
        .lead_model
        .as_deref()
        .or_else(|| edited_default?.model_id.as_deref());
    let lead_effort = setup
        .lead_effort
        .as_deref()
        .or_else(|| edited_default?.effort.as_deref());
    let mut model_error = None;
    if let Some(model_id) = lead_model
        && (switching_to.is_some() || request.current_model.as_deref() != Some(model_id))
    {
        match live.set_model(model_id.to_owned()).await {
            Ok(change) => changes.push(change),
            Err(error) => model_error = Some(error.to_string()),
        }
    }
    if model_error.is_none()
        && let Some(effort) = lead_effort
    {
        match live.set_thought_level(effort.to_owned()).await {
            Ok(change) => changes.push(change),
            Err(error) => {
                model_error = Some(t!(app::EFFORT_APPLY_FAILED, error = error).into_owned());
            }
        }
    }
    Ok(LiveSessionChange {
        switched_to: switched_to.map(str::to_owned),
        controls: Some(live.controls().await),
        model_error,
        applies_next_turn: changes.contains(&SettingChange::AfterThisTurn),
    })
}
