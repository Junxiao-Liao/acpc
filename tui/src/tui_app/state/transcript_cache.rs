use std::collections::BTreeSet;

use super::TranscriptItem;
use crate::tui_app::selection::RenderedLine;
use crate::tui_app::theme::ThemeId;

#[derive(Default)]
pub(crate) struct SettledRows {
    pub lines: usize,
    pub code_blocks: usize,
    pub streamed_len: usize,
}

#[derive(Default)]
pub(crate) struct TranscriptCache {
    pub version: u64,
    pub streamed_version: u64,
    pub settled: SettledRows,
    pub wrap_width: usize,
    pub full_detail: bool,
    pub shows_actors: bool,
    pub running_times: Vec<String>,
    pub theme_id: Option<ThemeId>,
    pub lines: Vec<RenderedLine>,
    pub expanded_tool_cards: BTreeSet<String>,
    pub code_blocks: Vec<String>,
    pub items: Vec<TranscriptItem>,
    pub item_lines: Vec<Vec<RenderedLine>>,
    pub item_blocks: Vec<Vec<String>>,
}
