use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use acpc_core::{
    Harness, HarnessProbeResult, LocalEventStore, LocalSettings, RegistryCatalogSnapshot,
    cached_registry_catalog, probe_harness_auto, sync_official_registry,
};
use acpc_protocol::capabilities::SessionModel;
use acpc_protocol::local_sessions::LocalSessionSummary;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub struct PendingOp {
    pub id: u64,
    pub label: String,
    pub started_at: Instant,
    pub cancel: CancellationToken,
}

#[derive(Clone)]
pub struct SetupSnapshot {
    pub harnesses: Vec<(String, Harness)>,
    pub settings: LocalSettings,
    pub catalog: RegistryCatalogSnapshot,
    pub harness_models: BTreeMap<String, Vec<SessionModel>>,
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
        sessions: Vec<LocalSessionSummary>,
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
}

pub async fn load_setup_snapshot(store: &LocalEventStore) -> SetupSnapshot {
    let (harnesses_res, settings_res, catalog_res, models_res) = tokio::join!(
        store.list_harnesses(),
        store.load_settings(),
        cached_registry_catalog(store),
        store.list_all_harness_models(),
    );
    SetupSnapshot {
        harnesses: harnesses_res
            .map(|map| map.into_iter().collect())
            .unwrap_or_default(),
        settings: settings_res.unwrap_or_default(),
        catalog: catalog_res.unwrap_or_default(),
        harness_models: models_res.unwrap_or_default(),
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
        let sessions = store.recent_sessions().await.unwrap_or_default();
        let _ = tx.send(BgResult::SessionsLoaded { sessions });
    });
}
