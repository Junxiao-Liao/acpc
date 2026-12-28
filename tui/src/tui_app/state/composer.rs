use std::time::Instant;

use acpc_core::LocalEventStore;
use acpc_core::workspace_files::WorkspaceFileIndex;
use tokio_util::sync::CancellationToken;

use crate::tui_app::editor::ComposerEditor;
use crate::tui_app::file_completion::FileMatches;

#[derive(Default)]
pub(crate) struct ComposerState {
    pub editor: ComposerEditor,
    pub slash_selected: usize,
    pub slash_popup_dismissed: Option<String>,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub draft_before_history: String,
    pub history_store: Option<LocalEventStore>,
    pub file_index: Option<WorkspaceFileIndex>,
    pub file_matches: Option<FileMatches>,
    pub file_index_loading: bool,
    pub file_index_loaded_at: Option<Instant>,
    pub file_scan_cancel: Option<CancellationToken>,
    pub file_scan_generation: u64,
    pub file_popup_selected: usize,
    pub file_popup_dismissed: Option<(usize, String)>,
}

impl ComposerState {
    pub(crate) fn holds_command(&self) -> bool {
        self.editor.text().starts_with('/')
    }

    pub(crate) fn reopen_popup_after_edit(&mut self) {
        self.slash_popup_dismissed
            .take_if(|dismissed| dismissed != self.editor.text());
    }
}
