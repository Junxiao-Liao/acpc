use std::path::Path;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::tui_app::background::{BgResult, spawn_file_index_scan};
use crate::tui_app::file_completion::{at_token_at_cursor, refresh_file_matches};
use crate::tui_app::state::TuiState;

fn cancel_file_index_scan(state: &mut TuiState) {
    if state.composer.file_scan_cancel.is_none() && !state.composer.file_index_loading {
        return;
    }
    state.composer.file_scan_generation =
        state.composer.file_scan_generation.wrapping_add(1).max(1);
    if let Some(cancellation) = state.composer.file_scan_cancel.take() {
        cancellation.cancel();
    }
    state.composer.file_index_loading = false;
}

pub(super) fn maybe_scan_file_index(
    state: &mut TuiState,
    local_cwd: &Path,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
) {
    refresh_file_matches(&mut state.composer);
    let token = at_token_at_cursor(state.composer.editor.text(), state.composer.editor.cursor());
    if state.overlay.overlay.is_some() || token.is_none() {
        cancel_file_index_scan(state);
        return;
    }
    if state.composer.file_index_loading {
        return;
    }
    let stale = state
        .composer
        .file_index_loaded_at
        .is_none_or(|loaded| loaded.elapsed().as_secs() > 30);
    if !stale {
        return;
    }
    state.composer.file_scan_generation =
        state.composer.file_scan_generation.wrapping_add(1).max(1);
    let scan_id = state.composer.file_scan_generation;
    let cancellation = CancellationToken::new();
    state.composer.file_scan_cancel = Some(cancellation.clone());
    state.composer.file_index_loading = true;
    spawn_file_index_scan(
        local_cwd.to_path_buf(),
        scan_id,
        cancellation,
        bg_tx.clone(),
    );
}
