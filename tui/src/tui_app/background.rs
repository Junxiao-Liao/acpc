use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use acpc_core::{
    ActiveOrchestration, Harness, HarnessProbeResult, LiveSession, LocalEventStore, LocalSettings,
    RegistryCatalogSnapshot, TierPreferenceValues, cached_registry_catalog, probe_harness_auto,
    sync_official_registry,
};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionControls, SessionModel};
use acpc_protocol::history::HistoryPage;
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::orchestration::Tier;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::tui_app::input::FusionApply;

#[derive(Clone, PartialEq, Eq)]
pub enum PendingOpKind {
    LoadingSetup,
    SyncingRegistry,
    ProbingHarness(String),
    SavingHarness,
    DeletingHarness,
    UpdatingHarnessModel,
    ApplyingFusion,
    LoadingModels,
    ConnectingSession,
    ResumingSession,
    SwitchingHarness,
    LoadingHistory,
}

impl PendingOpKind {
    pub fn uses_scoped_indicator(&self) -> bool {
        matches!(
            self,
            Self::LoadingSetup
                | Self::SyncingRegistry
                | Self::ProbingHarness(_)
                | Self::SavingHarness
                | Self::ApplyingFusion
                | Self::LoadingModels
        )
    }

    pub fn blocks_launch(&self) -> bool {
        matches!(self, Self::ConnectingSession | Self::ResumingSession)
    }
}

pub struct PendingOp {
    pub id: u64,
    pub kind: PendingOpKind,
    pub label: String,
    pub started_at: Instant,
    pub cancel: CancellationToken,
}

#[derive(Clone, Default)]
pub struct SetupSnapshot {
    pub harnesses: Vec<(String, Harness)>,
    pub settings: LocalSettings,
    pub catalog: RegistryCatalogSnapshot,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub tier_preferences: BTreeMap<(Tier, String), TierPreferenceValues>,
    pub load_error: Option<String>,
}

pub enum BgResult {
    RegistrySynced {
        op_id: u64,
        outcome: Result<(RegistryCatalogSnapshot, SetupSnapshot), String>,
    },
    HarnessProbed {
        op_id: u64,
        label: String,
        harness_id: Option<String>,
        in_form: bool,
        outcome: Result<(Harness, HarnessProbeResult), String>,
    },
    SetupLoaded {
        op_id: Option<u64>,
        snapshot: SetupSnapshot,
    },
    SessionsLoaded {
        sessions: Result<Vec<LocalSessionSummary>, String>,
    },
    HistoryLoaded {
        op_id: u64,
        session_id: uuid::Uuid,
        outcome: Result<HistoryPage, String>,
    },
    HarnessSaved {
        op_id: u64,
        id: String,
        snapshot: SetupSnapshot,
        note: Option<String>,
        error: Option<String>,
    },
    HarnessDeleted {
        op_id: u64,
        id: String,
        snapshot: SetupSnapshot,
        error: Option<String>,
    },
    HarnessModelUpdated {
        op_id: u64,
        id: String,
        model_id: Option<String>,
        snapshot: SetupSnapshot,
        error: Option<String>,
    },
    HarnessModelsLoaded {
        op_id: u64,
        harness_id: String,
        outcome: Result<Vec<SessionModel>, String>,
    },
    FusionApplied {
        op_id: u64,
        outcome: Result<Box<FusionOutcome>, String>,
    },
}

async fn load_tier_preferences<'a>(
    store: &LocalEventStore,
    harness_ids: impl Iterator<Item = &'a String>,
) -> BTreeMap<(Tier, String), TierPreferenceValues> {
    let mut values = BTreeMap::new();
    for harness_id in harness_ids {
        for tier in [Tier::Lead, Tier::Middle, Tier::Worker] {
            if let Ok(preference) = store.get_tier_preferences(tier, harness_id).await
                && preference.model_id.is_some()
            {
                values.insert((tier, harness_id.clone()), preference);
            }
        }
    }
    values
}

pub async fn load_startup_snapshot(store: &LocalEventStore) -> anyhow::Result<SetupSnapshot> {
    let harnesses = store.list_harnesses().await?;
    let settings = store.load_settings().await?;
    let tier_preferences = load_tier_preferences(store, harnesses.keys()).await;
    let harness_effort_options = store
        .list_all_harness_effort_options()
        .await
        .unwrap_or_default();
    Ok(SetupSnapshot {
        harnesses: harnesses.into_iter().collect(),
        settings,
        catalog: RegistryCatalogSnapshot::default(),
        harness_models: BTreeMap::new(),
        harness_effort_options,
        harness_current_effort: BTreeMap::new(),
        tier_preferences,
        load_error: None,
    })
}

pub async fn load_setup_snapshot(store: &LocalEventStore) -> SetupSnapshot {
    let (harnesses_res, settings_res, catalog_res, models_res, effort_options_res) = tokio::join!(
        store.list_harnesses(),
        store.load_settings(),
        cached_registry_catalog(store),
        store.list_all_harness_models(),
        store.list_all_harness_effort_options(),
    );
    let mut errors = Vec::new();
    let harnesses = harnesses_res.unwrap_or_else(|error| {
        errors.push(format!("harnesses: {error}"));
        Default::default()
    });
    let settings = settings_res.unwrap_or_else(|error| {
        errors.push(format!("settings: {error}"));
        Default::default()
    });
    let catalog = catalog_res.unwrap_or_else(|error| {
        errors.push(format!("registry catalog: {error}"));
        Default::default()
    });
    let harness_models = models_res.unwrap_or_else(|error| {
        errors.push(format!("models: {error}"));
        Default::default()
    });
    let harness_effort_options = effort_options_res.unwrap_or_else(|error| {
        errors.push(format!("effort options: {error}"));
        Default::default()
    });
    let tier_preferences = load_tier_preferences(store, harnesses.keys()).await;
    SetupSnapshot {
        harnesses: harnesses.into_iter().collect(),
        settings,
        catalog,
        harness_models,
        harness_effort_options,
        harness_current_effort: BTreeMap::new(),
        tier_preferences,
        load_error: (!errors.is_empty()).then(|| errors.join("; ")),
    }
}

pub fn spawn_sync_registry(
    op_id: u64,
    store: LocalEventStore,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err("Registry sync cancelled.".to_owned()),
            res = sync_official_registry(&store) => match res {
                Ok(catalog) => {
                    let snapshot = load_setup_snapshot(&store).await;
                    Ok((catalog, snapshot))
                }
                Err(error) => Err(error.to_string()),
            }
        };
        let _ = tx.send(BgResult::RegistrySynced { op_id, outcome });
    });
}

pub struct ProbeRequest {
    pub op_id: u64,
    pub label: String,
    pub harness_id: Option<String>,
    pub harness: Harness,
    pub local_cwd: PathBuf,
    pub in_form: bool,
}

pub fn spawn_probe_harness(
    store: LocalEventStore,
    req: ProbeRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    let ProbeRequest {
        op_id,
        label,
        harness_id,
        harness,
        local_cwd,
        in_form,
    } = req;
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err("Probe cancelled.".to_owned()),
            res = probe_harness_auto(&harness, &local_cwd) => match res {
                Ok((resolved, result)) => {
                    if let Some(id) = harness_id.as_deref() {
                        if resolved.args != harness.args {
                            let _ = store.upsert_harness(id, &resolved).await;
                        }
                        if !result.models.is_empty() {
                            let _ = store.replace_harness_models(id, result.models.clone()).await;
                        }
                        let _ = store
                            .replace_harness_effort_options(id, result.effort_options.clone())
                            .await;
                    }
                    Ok((resolved, result))
                }
                Err(error) => Err(error.to_string()),
            }
        };
        let _ = tx.send(BgResult::HarnessProbed {
            op_id,
            label,
            harness_id,
            in_form,
            outcome,
        });
    });
}

pub struct SaveHarnessRequest {
    pub op_id: u64,
    pub original_id: Option<String>,
    pub id: String,
    pub harness: Harness,
    pub local_cwd: PathBuf,
    pub discovered_models: Vec<SessionModel>,
    pub auto_detect: bool,
}

pub fn spawn_save_harness(
    store: LocalEventStore,
    req: SaveHarnessRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    let SaveHarnessRequest {
        op_id,
        original_id,
        id,
        mut harness,
        local_cwd,
        mut discovered_models,
        auto_detect,
    } = req;
    tokio::spawn(async move {
        let mut note = None;
        if auto_detect && harness.args.is_empty() {
            let detected = tokio::select! {
                _ = cancel.cancelled() => None,
                res = probe_harness_auto(&harness, &local_cwd) => Some(res),
            };
            if let Some(Ok((resolved, probe))) = detected {
                if resolved.args != harness.args {
                    note = Some(format!(
                        "detected `{} {}`",
                        resolved.command,
                        resolved.args.join(" ")
                    ));
                }
                harness = resolved;
                if discovered_models.is_empty() && !probe.models.is_empty() {
                    discovered_models = probe.models;
                }
            }
        }
        if let Some(old_id) = original_id
            && old_id != id
        {
            let _ = store.delete_harness(&old_id).await;
        }
        let error = match store.upsert_harness(&id, &harness).await {
            Ok(()) => {
                if !discovered_models.is_empty() {
                    let _ = store.replace_harness_models(&id, discovered_models).await;
                }
                None
            }
            Err(error) => Some(error.to_string()),
        };
        let snapshot = load_setup_snapshot(&store).await;
        let _ = tx.send(BgResult::HarnessSaved {
            op_id,
            id,
            snapshot,
            note,
            error,
        });
    });
}

pub fn spawn_delete_harness(
    op_id: u64,
    store: LocalEventStore,
    id: String,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let error = store.delete_harness(&id).await.err().map(|e| e.to_string());
        let snapshot = load_setup_snapshot(&store).await;
        let _ = tx.send(BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        });
    });
}

pub fn spawn_set_harness_default_model(
    op_id: u64,
    store: LocalEventStore,
    id: String,
    model_id: Option<String>,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let error = store
            .set_harness_default_model(&id, model_id.as_deref())
            .await
            .err()
            .map(|e| e.to_string());
        let snapshot = load_setup_snapshot(&store).await;
        let _ = tx.send(BgResult::HarnessModelUpdated {
            op_id,
            id,
            model_id,
            snapshot,
            error,
        });
    });
}

pub struct FusionApplyRequest {
    pub op_id: u64,
    pub apply: FusionApply,
    pub orchestration: Option<ActiveOrchestration>,
    pub settings_to_save: Option<LocalSettings>,
    pub live: Option<LiveSession>,
    pub current_harness: String,
    pub current_model: Option<String>,
    pub local_cwd: PathBuf,
}

pub struct FusionOutcome {
    pub apply: FusionApply,
    pub orchestration: Option<ActiveOrchestration>,
    pub saved_settings: Option<LocalSettings>,
    pub switched_to: Option<String>,
    pub controls: Option<SessionControls>,
    pub model_error: Option<String>,
}

pub fn spawn_apply_fusion(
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
            if apply.save_default {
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
            }
            let mut switched_to = None;
            let mut controls = None;
            let mut model_error = None;
            if let Some(live) = live {
                if apply.save_default {
                    live.clear_orchestration_override().await;
                } else {
                    live.set_orchestration_override(orchestration.clone()).await;
                }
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
            _ = cancel.cancelled() => Err("Tier update cancelled.".to_owned()),
            result = work => result.map_err(|error| error.to_string()),
        };
        let _ = tx.send(BgResult::FusionApplied { op_id, outcome });
    });
}

pub fn spawn_load_harness_models(
    op_id: u64,
    store: LocalEventStore,
    harness_id: String,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let outcome = store
            .list_harness_models(&harness_id)
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(BgResult::HarnessModelsLoaded {
            op_id,
            harness_id,
            outcome,
        });
    });
}

pub fn spawn_reload_setup(
    op_id: Option<u64>,
    store: LocalEventStore,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let snapshot = load_setup_snapshot(&store).await;
        let _ = tx.send(BgResult::SetupLoaded { op_id, snapshot });
    });
}

pub fn spawn_load_sessions(store: LocalEventStore, tx: mpsc::UnboundedSender<BgResult>) {
    tokio::spawn(async move {
        let sessions = store
            .recent_sessions()
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(BgResult::SessionsLoaded { sessions });
    });
}

pub fn spawn_load_history(
    op_id: u64,
    store: LocalEventStore,
    session_id: uuid::Uuid,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let outcome = store
            .history_page(session_id, None)
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(BgResult::HistoryLoaded {
            op_id,
            session_id,
            outcome,
        });
    });
}
