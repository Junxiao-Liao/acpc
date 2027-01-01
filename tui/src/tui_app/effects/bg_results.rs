use std::path::PathBuf;
use std::time::Instant;

use acpc_core::workspace_files::WorkspaceFileIndex;
use acpc_protocol::local_sessions::LocalSessionSummary;
use rust_i18n::t;

use super::bg_results_fusion::apply_fusion_applied;
use super::bg_results_probe::{apply_harness_probed, stop_waiting_for_probe};
use super::bg_results_setup::{apply_registry_synced, apply_setup_loaded};
use crate::strings::{app, commands};
use crate::tui_app::background::BgResult;
use crate::tui_app::bg_results_harness::{
    apply_harness_deleted, apply_harness_saved, show_save_failure,
};
use crate::tui_app::clipboard::copy_conversation;
use crate::tui_app::conversation_tree::apply_tree_progress;
use crate::tui_app::cpu_profile::show_cpu_profile;
use crate::tui_app::history_view::clear_to_disconnected_draft;
use crate::tui_app::overlay_state::{
    Overlay, matching_sessions, row_of_session, session_at_row, suggested_session_row,
};
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::stored_conversation::StoredConversation;

pub(crate) fn apply_bg_result(result: BgResult, state: &mut TuiState) {
    match result {
        BgResult::FileIndexLoaded {
            scan_id,
            index,
            is_complete,
        } => apply_file_index_loaded(state, scan_id, index, is_complete),
        BgResult::RegistrySynced { op_id, outcome } => {
            if state.finish_pending_op(op_id) {
                apply_registry_synced(state, outcome);
            }
        }
        BgResult::HarnessProbed {
            op_id,
            label,
            harness_id,
            in_form,
            outcome,
        } => {
            if state.finish_pending_op(op_id) {
                apply_harness_probed(state, &label, harness_id.as_deref(), in_form, outcome);
            } else {
                stop_waiting_for_probe(state);
            }
        }
        BgResult::SetupLoaded { op_id, snapshot } => {
            if let Some(id) = op_id {
                state.finish_pending_op(id);
            }
            apply_setup_loaded(state, snapshot);
        }
        BgResult::CpuProfileSaved(saved) => show_cpu_profile(state, saved),
        BgResult::Exported(exported) => show_export(state, exported),
        BgResult::ConversationToCopy(conversation) => copy_loaded(state, conversation),
        BgResult::Tree { request, progress } => apply_tree_progress(state, request, progress),
        BgResult::SessionsLoaded { sessions } => apply_sessions_loaded(state, sessions),
        BgResult::SessionDeleted { id, error } => apply_session_deleted(state, id, error),
        BgResult::FusionApplied { op_id, outcome } => {
            state.finish_pending_op(op_id);
            apply_fusion_applied(state, outcome);
        }
        BgResult::HarnessSaved {
            op_id,
            id,
            renamed_from,
            snapshot,
            note,
            problem,
            error,
        } => {
            if error.is_none() && renamed_from.is_some_and(|name| name == state.session.harness) {
                state.session.harness.clone_from(&id);
            }
            match error {
                Some(error) => show_save_failure(state, op_id, error),
                None => apply_harness_saved(state, op_id, &id, snapshot, note, problem),
            }
        }
        BgResult::HarnessDeleted {
            op_id,
            id,
            snapshot,
            error,
        } => apply_harness_deleted(state, op_id, &id, snapshot, error),
    }
}

fn show_export(state: &mut TuiState, exported: Result<PathBuf, String>) {
    match exported {
        Ok(path) => state.set_toast(
            t!(app::EXPORTED_TOAST, path = path.display()).into_owned(),
            ToastKind::Success,
        ),
        Err(error) => state.set_toast(
            t!(app::EXPORT_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn copy_loaded(state: &mut TuiState, conversation: Result<StoredConversation, String>) {
    match conversation {
        Ok(conversation) if conversation.turns > 0 => copy_conversation(state, &conversation),
        Ok(_) => state.set_toast(t!(commands::NOTHING_TO_COPY), ToastKind::Info),
        Err(error) => state.set_toast(
            t!(app::HISTORY_LOAD_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn apply_file_index_loaded(
    state: &mut TuiState,
    scan_id: u64,
    index: Result<WorkspaceFileIndex, String>,
    is_complete: bool,
) {
    let composer = &mut state.composer;
    let has_all_files = composer.file_index_loaded_at.is_some();
    if scan_id != composer.file_scan_generation || (has_all_files && !is_complete) {
        return;
    }
    if is_complete {
        composer.file_index_loading = false;
        composer.file_scan_cancel = None;
        composer.file_index_loaded_at = Some(Instant::now());
    }
    match index {
        Ok(index) => {
            composer.file_index = Some(index);
            composer.file_matches = None;
        }
        Err(error) => state.set_toast(
            t!(app::FILES_NOT_READ, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn apply_sessions_loaded(state: &mut TuiState, sessions: Result<Vec<LocalSessionSummary>, String>) {
    let sessions = match sessions {
        Ok(sessions) => sessions,
        Err(error) => {
            state.set_toast(
                t!(app::RECENT_SESSIONS_LOAD_FAILED, error = error).into_owned(),
                ToastKind::Error,
            );
            return;
        }
    };
    state.session.cached_sessions.clone_from(&sessions);
    let open_session = state.open_session_id();
    if let Some(Overlay::Sessions {
        sessions: shown,
        selected,
        query,
        pending_delete,
        ..
    }) = state.overlay.overlay.as_mut()
    {
        let untouched = *selected == suggested_session_row(shown, query.value(), open_session);
        let chosen = session_at_row(shown, query.value(), *selected);
        *shown = sessions;
        if pending_delete
            .as_ref()
            .is_some_and(|(id, _)| !shown.iter().any(|item| item.id == *id))
        {
            *pending_delete = None;
        }
        *selected = match chosen {
            _ if untouched => suggested_session_row(shown, query.value(), open_session),
            Some(id) => row_of_session(shown, query.value(), id).unwrap_or(0),
            None => 0,
        };
    }
}

fn apply_session_deleted(state: &mut TuiState, id: uuid::Uuid, error: Option<String>) {
    if let Some(error) = error {
        state.set_toast(
            t!(app::SESSION_DELETE_FAILED, error = error).into_owned(),
            ToastKind::Error,
        );
        return;
    }
    state.session.cached_sessions.retain(|item| item.id != id);
    if let Some(Overlay::Sessions {
        sessions,
        selected,
        scroll,
        query,
        pending_delete,
    }) = state.overlay.overlay.as_mut()
    {
        sessions.retain(|item| item.id != id);
        if pending_delete
            .as_ref()
            .is_some_and(|(pending_id, _)| *pending_id == id)
        {
            *pending_delete = None;
        }
        let max_row = matching_sessions(sessions, query.value()).count();
        *selected = (*selected).min(max_row);
        *scroll = (*scroll).min(*selected);
    }
    if state.session.logical_session_id == Some(id) {
        clear_to_disconnected_draft(state);
        state.overlay.hidden_form = None;
    }
    let short = id.to_string()[..8].to_owned();
    state.set_toast(
        t!(app::SESSION_DELETED, short = short).into_owned(),
        ToastKind::Info,
    );
}
