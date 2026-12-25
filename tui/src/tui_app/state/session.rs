use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use acpc_core::ActiveOrchestration;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::local_sessions::LocalSessionSummary;
use uuid::Uuid;

use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::history_view::SessionHistoryView;
use crate::tui_app::submitted_prompt::SubmittedPrompt;

#[derive(Default)]
pub(crate) struct SessionState {
    pub logical_session_id: Option<Uuid>,
    pub local_cwd: PathBuf,
    pub harness: String,
    pub approval_mode: String,
    pub next_mode: Option<String>,
    pub orchestration: Option<ActiveOrchestration>,
    pub controls: SessionControls,
    pub active_turn: Option<Uuid>,
    pub turn_started_at: Option<Instant>,
    pub last_seq: i64,
    pub cached_setup: Option<SetupSnapshot>,
    pub cached_sessions: Vec<LocalSessionSummary>,
    pub session_connected: bool,
    pub session_history: SessionHistoryView,
    pub queued_count: usize,
    pub queued_prompt_rows: HashMap<Uuid, usize>,
    pub queued_launch_prompts: Vec<SubmittedPrompt>,
}

impl SessionState {
    pub(crate) fn enter_mode(&mut self, mode_id: String) {
        self.approval_mode = mode_id;
        self.next_mode = None;
    }
}
