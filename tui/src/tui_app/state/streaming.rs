use std::collections::{BTreeMap, BTreeSet, HashMap};

use uuid::Uuid;

use crate::tui_app::render::tools::images::ImageFiles;
use crate::tui_app::research_runs::ResearchRun;
use crate::tui_app::state::core::{TerminalStream, TranscriptItem, WorkersFocus};
use crate::tui_app::worker_tree::{WorkerKey, WorkerNode};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum FocusedTranscriptItem {
    Thought(usize),
    StreamingThought,
    ToolCard(String),
    Worker(String),
    Research(Uuid),
}

#[derive(Default)]
pub(crate) struct StreamingState {
    pub transcript: Vec<TranscriptItem>,
    pub image_files: ImageFiles,
    pub expanded_transcript_folds: BTreeSet<usize>,
    pub streaming_thought_expanded: bool,
    pub expanded_tool_cards: BTreeSet<String>,
    pub focused_transcript_item: Option<FocusedTranscriptItem>,
    pub full_detail: bool,
    pub streaming_assistant: String,
    pub streaming_thought: String,
    pub streaming_actor: Option<String>,
    pub streaming_message_id: Option<String>,
    pub message_positions: BTreeMap<String, usize>,
    pub terminal_streams: HashMap<String, TerminalStream>,
    pub terminal_tool_calls: HashMap<String, String>,
    pub binding_start_index: usize,
    pub transcript_version: u64,
    pub streamed_version: u64,
    pub workers: BTreeMap<WorkerKey, WorkerNode>,
    pub research_runs: BTreeMap<Uuid, ResearchRun>,
    pub worker_selected: Option<WorkerKey>,
    pub workers_focus: WorkersFocus,
    pub workers_scroll: usize,
}
