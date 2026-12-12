use std::path::Path;

use acpc_core::{Harness, LocalEventStore, probe_harness, sync_official_registry};

use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{
    ActiveSession, build_harnesses_overlay, perform_switch, start_new_session,
};
use crate::tui_app::state::TuiState;

pub async fn handle_sync_registry(
    active: &Option<ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    match sync_official_registry(store).await {
        Ok(snapshot) => {
            let count = snapshot.agents.len();
            let ov = build_harnesses_overlay(
                store,
                active.is_none(),
                format!("Synced {count} agent(s) from the official ACP Registry."),
                false,
            )
            .await;
            state.overlay = Some(Overlay::Harnesses(ov));
        }
        Err(error) => {
            if let Some(Overlay::Harnesses(ref mut ov)) = state.overlay {
                ov.status = format!("Registry sync failed: {error}");
                ov.status_is_error = true;
            } else {
                state.notice = format!("Registry sync failed: {error}");
            }
        }
    }
}

pub async fn handle_probe_harness(
    label: String,
    harness: Harness,
    in_form: bool,
    local_cwd: &Path,
    state: &mut TuiState,
) {
    let outcome = probe_harness(&harness, local_cwd).await;
    if let Some(Overlay::Harnesses(ref mut ov)) = state.overlay {
        if in_form && let Some(ref mut form) = ov.form {
            form.probe_status = Some(match outcome {
                Ok(result) => Ok(result.summary()),
                Err(error) => Err(error.to_string()),
            });
            return;
        }
        match outcome {
            Ok(result) => {
                ov.status = format!("Test '{label}': OK · {}", result.summary());
                ov.status_is_error = false;
            }
            Err(error) => {
                ov.status = format!("Test '{label}' failed: {error}");
                ov.status_is_error = true;
            }
        }
    }
}

pub async fn handle_save_harness(
    original_id: Option<String>,
    id: String,
    harness: Harness,
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
) {
    if let Some(old_id) = original_id
        && old_id != id
    {
        let _ = store.delete_harness(&old_id).await;
    }
    match store.upsert_harness(&id, &harness).await {
        Ok(()) => {
            let msg = format!("Saved harness '{id}'.");
            if active.is_none() {
                match start_new_session(store, local_cwd, Some(&id), None, None, state).await {
                    Ok(started) => {
                        *active = Some(started);
                        state.overlay = None;
                        state.notice = format!("Connected to '{id}'. Ready to chat!");
                        return;
                    }
                    Err(error) => {
                        let ov = build_harnesses_overlay(
                            store,
                            true,
                            format!("Saved '{id}', launch failed: {error}"),
                            true,
                        )
                        .await;
                        state.overlay = Some(Overlay::Harnesses(ov));
                        return;
                    }
                }
            }
            let ov = build_harnesses_overlay(store, false, msg, false).await;
            state.overlay = Some(Overlay::Harnesses(ov));
        }
        Err(error) => {
            if let Some(Overlay::Harnesses(ref mut ov)) = state.overlay {
                if let Some(ref mut form) = ov.form {
                    form.error = error.to_string();
                } else {
                    ov.status = format!("Save failed: {error}");
                    ov.status_is_error = true;
                }
            }
        }
    }
}

pub async fn handle_delete_harness(
    id: String,
    active: &Option<ActiveSession>,
    store: &LocalEventStore,
    state: &mut TuiState,
) {
    match store.delete_harness(&id).await {
        Ok(_) => {
            let ov = build_harnesses_overlay(
                store,
                active.is_none(),
                format!("Removed harness '{id}'."),
                false,
            )
            .await;
            state.overlay = Some(Overlay::Harnesses(ov));
        }
        Err(error) => {
            state.notice = format!("Delete failed: {error}");
        }
    }
}

pub async fn handle_select_default_harness(
    id: String,
    active: &mut Option<ActiveSession>,
    store: &LocalEventStore,
    local_cwd: &Path,
    state: &mut TuiState,
) {
    if let Ok(mut settings) = store.load_settings().await {
        settings.lead_harness = Some(id.clone());
        let _ = store.save_settings(&settings).await;
    }
    if let Some(live) = active.as_mut() {
        if state.harness != id {
            perform_switch(live, store, local_cwd, &id, state).await;
        } else {
            state.notice = format!("Default harness set to '{id}'.");
        }
    } else {
        match start_new_session(store, local_cwd, Some(&id), None, None, state).await {
            Ok(started) => {
                *active = Some(started);
                state.notice = format!("Connected to '{id}'.");
            }
            Err(error) => {
                state.notice = format!("Launch failed: {error}");
            }
        }
    }
}
