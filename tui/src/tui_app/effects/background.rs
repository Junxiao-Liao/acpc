use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acpc_core::workspace_files::{WorkspaceFileIndex, find_workspace_files};
use acpc_core::{
    DEFAULT_MODEL_EFFORT_KEY, Harness, HarnessProbeResult, LocalEventStore, LocalSettings,
    RegistryCatalogSnapshot, TierPreferenceValues, cached_registry_catalog, probe_harness_auto,
    probe_harness_auto_for_model, record_model_effort_options, sync_official_registry,
};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::strings::app;

const FILES_SO_FAR_EVERY: Duration = Duration::from_secs(1);

pub(crate) use super::pending_op::{PendingOp, PendingOpKind};
pub(crate) use crate::tui_app::background_fusion::{
    FusionApplyRequest, FusionOutcome, spawn_apply_fusion,
};

#[derive(Clone, Default)]
pub(crate) struct SetupSnapshot {
    pub harnesses: Vec<(String, Harness)>,
    pub settings: LocalSettings,
    pub catalog: RegistryCatalogSnapshot,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
    pub harness_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub harness_model_effort_options: BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>,
    pub harness_model_efforts: BTreeMap<String, BTreeMap<String, String>>,
    pub harness_current_effort: BTreeMap<String, String>,
    pub tier_preferences: BTreeMap<(Tier, String), TierPreferenceValues>,
    pub load_error: Option<String>,
}

pub(crate) enum BgResult {
    FileIndexLoaded {
        scan_id: u64,
        index: Result<WorkspaceFileIndex, String>,
        is_complete: bool,
    },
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
    HarnessSaved {
        op_id: u64,
        id: String,
        renamed_from: Option<String>,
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
    FusionApplied {
        op_id: u64,
        outcome: Result<Box<FusionOutcome>, String>,
    },
}

impl BgResult {
    pub(crate) fn save_error(&self) -> Option<&str> {
        match self {
            Self::HarnessSaved { error, .. } => error.as_deref(),
            Self::FusionApplied { outcome, .. } => outcome.as_ref().err().map(String::as_str),
            _ => None,
        }
    }
}

async fn load_tier_preferences<'a>(
    store: &LocalEventStore,
    harness_ids: impl Iterator<Item = &'a String>,
) -> BTreeMap<(Tier, String), TierPreferenceValues> {
    let mut values = BTreeMap::new();
    for harness_id in harness_ids {
        for tier in [Tier::Lead, Tier::Middle, Tier::Worker] {
            if let Ok(preference) = store.get_tier_preferences(tier, harness_id).await
                && (preference.model_id.is_some() || preference.effort.is_some())
            {
                values.insert((tier, harness_id.clone()), preference);
            }
        }
    }
    values
}

pub(crate) async fn load_startup_snapshot(
    store: &LocalEventStore,
) -> anyhow::Result<SetupSnapshot> {
    let harnesses = store.list_harnesses().await?;
    let settings = store.load_settings().await?;
    let tier_preferences = load_tier_preferences(store, harnesses.keys()).await;
    let (harness_effort_options, harness_model_effort_options, harness_model_efforts) = tokio::join!(
        store.list_all_harness_effort_options(),
        store.list_all_harness_model_effort_options(),
        store.list_all_model_efforts(),
    );
    Ok(SetupSnapshot {
        harnesses: harnesses.into_iter().collect(),
        settings,
        catalog: RegistryCatalogSnapshot::default(),
        harness_models: BTreeMap::new(),
        harness_effort_options: harness_effort_options.unwrap_or_default(),
        harness_model_effort_options: harness_model_effort_options.unwrap_or_default(),
        harness_model_efforts: harness_model_efforts.unwrap_or_default(),
        harness_current_effort: BTreeMap::new(),
        tier_preferences,
        load_error: None,
    })
}

pub(crate) async fn load_setup_snapshot(store: &LocalEventStore) -> SetupSnapshot {
    let (
        harnesses_res,
        settings_res,
        catalog_res,
        models_res,
        effort_options_res,
        model_effort_options_res,
        model_efforts_res,
    ) = tokio::join!(
        store.list_harnesses(),
        store.load_settings(),
        cached_registry_catalog(store),
        store.list_all_harness_models(),
        store.list_all_harness_effort_options(),
        store.list_all_harness_model_effort_options(),
        store.list_all_model_efforts(),
    );
    let mut errors = Vec::new();
    let harnesses = harnesses_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_HARNESSES, error = error).into_owned());
        Default::default()
    });
    let settings = settings_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_SETTINGS, error = error).into_owned());
        Default::default()
    });
    let catalog = catalog_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_CATALOG, error = error).into_owned());
        Default::default()
    });
    let harness_models = models_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_MODELS, error = error).into_owned());
        Default::default()
    });
    let harness_effort_options = effort_options_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_EFFORTS, error = error).into_owned());
        Default::default()
    });
    let harness_model_effort_options = model_effort_options_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_EFFORTS, error = error).into_owned());
        Default::default()
    });
    let harness_model_efforts = model_efforts_res.unwrap_or_else(|error| {
        errors.push(t!(app::LOAD_ERROR_EFFORTS, error = error).into_owned());
        Default::default()
    });
    let tier_preferences = load_tier_preferences(store, harnesses.keys()).await;
    SetupSnapshot {
        harnesses: harnesses.into_iter().collect(),
        settings,
        catalog,
        harness_models,
        harness_effort_options,
        harness_model_effort_options,
        harness_model_efforts,
        harness_current_effort: BTreeMap::new(),
        tier_preferences,
        load_error: (!errors.is_empty()).then(|| errors.join("; ")),
    }
}

pub(crate) fn spawn_sync_registry(
    op_id: u64,
    store: LocalEventStore,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(t!(app::WORKER_STATUS_CANCELLED).into_owned()),
            res = sync_official_registry(&store) => match res {
                Ok(catalog) => {
                    let snapshot = Box::pin(load_setup_snapshot(&store)).await;
                    Ok((catalog, snapshot))
                }
                Err(error) => Err(error.to_string()),
            }
        };
        let _ = tx.send(BgResult::RegistrySynced { op_id, outcome });
    });
}

pub(crate) struct ProbeRequest {
    pub op_id: u64,
    pub label: String,
    pub harness_id: Option<String>,
    pub harness: Harness,
    pub local_cwd: PathBuf,
    pub in_form: bool,
    pub model_id: Option<String>,
}

pub(crate) fn spawn_probe_harness(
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
        model_id,
    } = req;
    tokio::spawn(async move {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(t!(app::WORKER_STATUS_CANCELLED).into_owned()),
            res = probe_harness_auto_for_model(&harness, &local_cwd, model_id.as_deref()) => match res {
                Ok((mut resolved, result)) => {
                    if let Some(id) = harness_id.as_deref() {
                        if resolved.args != harness.args {
                            let _ = store.upsert_harness(id, &resolved).await;
                        }
                        if !result.models.is_empty() {
                            let _ = store.replace_harness_models(id, result.models.clone()).await;
                        }
                        if let Some(model_id) = result.current_model.as_deref() {
                            record_model_effort_options(
                                &store,
                                id,
                                model_id,
                                result.effort_options.clone(),
                            )
                            .await;
                        } else if !result.effort_options.is_empty() {
                            let _ = store
                                .replace_harness_effort_options(id, result.effort_options.clone())
                                .await;
                        }
                        if resolved.default_model.as_deref() == Some("default")
                            && !result
                                .models
                                .iter()
                                .any(|model| model.id == "default")
                        {
                            let replacement = result.current_model.as_deref().filter(|current| {
                                result.models.iter().any(|model| model.id == *current)
                            });
                            let _ = store.set_harness_default_model(id, replacement).await;
                            resolved.default_model = replacement.map(str::to_owned);
                        }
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

pub(crate) struct SaveHarnessRequest {
    pub original_id: Option<String>,
    pub id: String,
    pub harness: Harness,
    pub local_cwd: PathBuf,
    pub discovered_models: Vec<SessionModel>,
    pub discovered_effort_model: Option<String>,
    pub discovered_effort_options: Vec<SessionConfigChoice>,
    pub default_effort: Option<String>,
    pub auto_detect: bool,
    pub quitting: CancellationToken,
}

pub(crate) fn spawn_save_harness(
    op_id: u64,
    store: LocalEventStore,
    req: SaveHarnessRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    let SaveHarnessRequest {
        original_id,
        id,
        mut harness,
        local_cwd,
        mut discovered_models,
        mut discovered_effort_model,
        mut discovered_effort_options,
        default_effort,
        auto_detect,
        quitting,
    } = req;
    tokio::spawn(async move {
        let mut notes = Vec::new();
        if auto_detect {
            let detected = tokio::select! {
                _ = cancel.cancelled() => None,
                _ = quitting.cancelled() => None,
                res = probe_harness_auto(&harness, &local_cwd) => Some(res),
            };
            if let Some(Ok((resolved, probe))) = detected {
                if resolved.args != harness.args {
                    notes.push(
                        t!(
                            app::DETECTED_COMMAND_NOTE,
                            command = resolved.command,
                            args = resolved.args.join(" ")
                        )
                        .into_owned(),
                    );
                }
                harness = resolved;
                if discovered_models.is_empty() && !probe.models.is_empty() {
                    discovered_models = probe.models;
                }
                if discovered_effort_options.is_empty() {
                    let probe_effort_model = probe.current_model;
                    if discovered_effort_model.is_none()
                        || discovered_effort_model == probe_effort_model
                    {
                        if discovered_effort_model.is_none() {
                            discovered_effort_model = probe_effort_model;
                        }
                        discovered_effort_options = probe.effort_options;
                    }
                }
            }
        }
        if cancel.is_cancelled() {
            return;
        }
        let saved = store.save_harness_under_free_name(original_id.as_deref(), &id, &harness);
        let error = match saved.await {
            Ok(()) => {
                if !discovered_models.is_empty() {
                    let _ = store.replace_harness_models(&id, discovered_models).await;
                }
                if let Some(model_id) = discovered_effort_model.as_deref() {
                    record_model_effort_options(
                        &store,
                        &id,
                        model_id,
                        discovered_effort_options.clone(),
                    )
                    .await;
                } else if !discovered_effort_options.is_empty() {
                    let _ = store
                        .replace_harness_effort_options(&id, discovered_effort_options.clone())
                        .await;
                }
                if let Some(effort) = default_effort.as_deref() {
                    let model_id = harness
                        .default_model
                        .as_deref()
                        .unwrap_or(DEFAULT_MODEL_EFFORT_KEY);
                    let saved = if effort.trim().is_empty() {
                        store.clear_model_effort(&id, model_id).await
                    } else {
                        store.set_model_effort(&id, model_id, effort).await
                    };
                    if let Err(error) = saved {
                        notes.push(t!(app::EFFORT_NOT_SAVED, error = error).into_owned());
                    }
                }
                None
            }
            Err(error) => Some(error.to_string()),
        };
        let snapshot = Box::pin(load_setup_snapshot(&store)).await;
        let _ = tx.send(BgResult::HarnessSaved {
            op_id,
            renamed_from: original_id.filter(|original_id| *original_id != id),
            id,
            snapshot,
            note: (!notes.is_empty()).then(|| notes.join(" · ")),
            error,
        });
    });
}

pub(crate) fn spawn_delete_harness(
    op_id: u64,
    store: LocalEventStore,
    id: String,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let error = store.delete_harness(&id).await.err().map(|e| e.to_string());
        let snapshot = Box::pin(load_setup_snapshot(&store)).await;
        let _ = tx.send(BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        });
    });
}

pub(crate) fn spawn_reload_setup(
    op_id: Option<u64>,
    store: LocalEventStore,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::spawn(async move {
        let snapshot = Box::pin(load_setup_snapshot(&store)).await;
        let _ = tx.send(BgResult::SetupLoaded { op_id, snapshot });
    });
}

pub(crate) fn spawn_load_sessions(store: LocalEventStore, tx: mpsc::UnboundedSender<BgResult>) {
    tokio::spawn(async move {
        let sessions = store
            .recent_sessions()
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(BgResult::SessionsLoaded { sessions });
    });
}

pub(crate) fn spawn_file_index_scan(
    root: PathBuf,
    scan_id: u64,
    cancellation: CancellationToken,
    tx: mpsc::UnboundedSender<BgResult>,
) {
    tokio::task::spawn_blocking(move || {
        let send = |index, is_complete| {
            let _ = tx.send(BgResult::FileIndexLoaded {
                scan_id,
                index,
                is_complete,
            });
        };
        let mut found = WorkspaceFileIndex::default();
        let mut sent_at = Instant::now();
        let end = find_workspace_files(&root, &cancellation, |entry| {
            found.entries.push(entry);
            if sent_at.elapsed() > FILES_SO_FAR_EVERY {
                send(Ok(found.clone()), false);
                sent_at = Instant::now();
            }
        });
        let index = end
            .map(|end| WorkspaceFileIndex {
                entries: found.entries,
                truncated: end.truncated,
                visited: end.visited,
            })
            .map_err(|error| error.to_string());
        send(index, true);
    });
}
