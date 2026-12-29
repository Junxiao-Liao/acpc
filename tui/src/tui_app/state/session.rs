use std::path::PathBuf;
use std::time::Instant;

use acpc_core::ActiveOrchestration;
use acpc_core::local_events::branch::BranchPoint;
use acpc_core::research::research_command_line;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::NextTurnSettings;
use acpc_protocol::local_sessions::LocalSessionSummary;
use acpc_protocol::orchestration::ResearchRequest;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::tui_app::background::SetupSnapshot;
use crate::tui_app::history_view::SessionHistoryView;
use crate::tui_app::session_ops::mode_change::ModeChange;
use crate::tui_app::submitted_prompt::SubmittedPrompt;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NextSession {
    New,
    Saved(Uuid),
    Fork,
    Branch(BranchPoint),
}

pub(crate) struct WaitingPrompt {
    pub turn_id: Uuid,
    pub text: String,
    pub research: Option<ResearchRequest>,
}

impl WaitingPrompt {
    pub(crate) fn as_typed(&self) -> String {
        self.research.as_ref().map_or_else(
            || self.text.clone(),
            |request| research_command_line(request, &self.text),
        )
    }
}

#[derive(Default)]
pub(crate) struct SessionState {
    pub logical_session_id: Option<Uuid>,
    pub branch_point: Option<BranchPoint>,
    pub stopping_session: Option<JoinHandle<()>>,
    pub local_cwd: PathBuf,
    pub harness: String,
    pub approval_mode: String,
    pub next_mode: Option<String>,
    pub mode_change: Option<ModeChange>,
    pub next_turn: NextTurnSettings,
    pub orchestration: Option<ActiveOrchestration>,
    pub tiers_named_on_command_line: bool,
    pub model_named_on_command_line: Option<String>,
    pub controls: SessionControls,
    pub active_turn: Option<Uuid>,
    pub turn_started_at: Option<Instant>,
    pub last_seq: i64,
    pub cached_setup: Option<SetupSnapshot>,
    pub cached_sessions: Vec<LocalSessionSummary>,
    pub session_connected: bool,
    pub session_history: SessionHistoryView,
    pub cancelling_turn: bool,
    pub waiting_prompts: Vec<WaitingPrompt>,
    pub queued_launch_prompts: Vec<SubmittedPrompt>,
    pub started_for_commands: bool,
    pub commands_expected_until: Option<Instant>,
    pub asked_to_leave_for: Option<NextSession>,
}

impl SessionState {
    pub(crate) fn stored_conversation(&self) -> Option<BranchPoint> {
        self.branch_point
            .or_else(|| self.logical_session_id.map(BranchPoint::end_of))
    }

    pub(crate) fn enter_mode(&mut self, mode_id: String) {
        self.approval_mode = mode_id;
        self.next_mode = None;
    }

    pub(crate) fn harness_of_next_turn(&self) -> &str {
        self.next_turn
            .harness_id
            .as_deref()
            .unwrap_or(&self.harness)
    }

    pub(crate) fn model_of_next_turn(&self) -> Option<&str> {
        let next = self.next_turn.model_id.as_deref();
        next.or_else(|| {
            let stays = self.next_turn.harness_id.is_none();
            self.controls.current_model.as_deref().filter(|_| stays)
        })
    }

    pub(crate) fn awaits_commands_of_harness(&self) -> bool {
        let is_unknown = |prompt: &SubmittedPrompt| prompt.is_unknown_to(&self.controls);
        self.controls.commands.is_empty()
            && self.queued_launch_prompts.iter().any(is_unknown)
            && self
                .commands_expected_until
                .is_some_and(|until| Instant::now() < until)
    }

    pub(crate) fn texts_waiting_for_a_turn(&self) -> impl Iterator<Item = &str> {
        let behind_the_running_turn = self
            .active_turn
            .map_or_default(|_| self.waiting_prompts.as_slice())
            .iter()
            .map(|prompt| prompt.text.as_str());
        let for_the_session = self.queued_launch_prompts.iter().map(SubmittedPrompt::text);
        behind_the_running_turn.chain(for_the_session)
    }
}
