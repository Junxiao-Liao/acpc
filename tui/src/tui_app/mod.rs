mod boards;
mod bridge;
mod composer;
mod connect;
mod conversation_tree;
pub(crate) mod cpu_profile;
mod effects;
mod forms;
mod history;
mod input;
mod render;
mod research;
mod runner;
mod runner_support;
mod selection;
mod state;
mod theme;
mod tiers;
mod workers;
pub(crate) use boards::board_actions;
pub(crate) use boards::board_state;
pub(crate) use boards::board_summary;
pub(crate) use boards::board_view;
pub(crate) use boards::render_board;
pub(crate) use bridge::bridge_actions;
pub(crate) use bridge::bridge_dock;
pub(crate) use bridge::bridge_overlay;
pub(crate) use bridge::sign_in_actions;
pub(crate) use composer::clipboard;
pub(crate) use composer::command_line;
pub(crate) use composer::commands;
pub(crate) use composer::composer_commands;
pub(crate) use composer::editor;
pub(crate) use composer::editor_keys;
pub(crate) use composer::file_completion;
pub(crate) use composer::submitted_prompt;
pub(crate) use composer::text_sanitize;
pub(crate) use connect::connect_actions;
pub(crate) use connect::connect_form_render;
pub(crate) use connect::connect_input;
pub(crate) use connect::connect_render;
pub(crate) use connect::connect_state;
pub(crate) use effects::actions;
pub(crate) use effects::background;
pub(crate) use effects::bg_results;
pub(crate) use effects::bg_results_harness;
pub(crate) use effects::conversation_actions;
pub(crate) use effects::frame_scheduler;
pub(crate) use effects::preference_actions;
pub(crate) use effects::session_bg_results;
pub(crate) use effects::session_ops;
pub(crate) use effects::terminal_events;
pub(crate) use effects::terminal_guard;
pub(crate) use forms::form_actions;
pub(crate) use forms::form_build;
pub(crate) use forms::form_input;
pub(crate) use forms::form_input_connect;
pub(crate) use forms::form_state;
pub(crate) use forms::harness_form_state;
pub(crate) use forms::question_form;
pub(crate) use history::history_actions;
pub(crate) use history::history_view;
pub(crate) use history::line_focus;
pub(crate) use history::side_question;
pub(crate) use history::stored_conversation;
pub(crate) use history::transcript_copy;
pub(crate) use history::transcript_folds;
pub(crate) use input::hit_targets;
pub(crate) use input::input_clipboard;
pub(crate) use input::input_overlays;
pub(crate) use input::model_picker_input;
pub(crate) use input::pointer;
pub(crate) use input::pointer_clicks;
pub(crate) use input::pointer_connect_clicks;
pub(crate) use input::pointer_tiers_clicks;
pub(crate) use input::text_input;
pub(crate) use input::word_boundary;
pub(crate) use render::docks::render_approval;
pub(crate) use render::docks::render_docks_misc;
pub(crate) use render::drawn_text;
pub(crate) use render::markdown;
pub(crate) use render::markdown_inline;
pub(crate) use render::markdown_parse;
pub(crate) use render::markdown_table;
pub(crate) use render::popups::render_overlays;
pub(crate) use render::popups::render_popups;
pub(crate) use render::render_transcript;
pub(crate) use render::render_welcome;
pub(crate) use render::screen_selection;
pub(crate) use render::tools::detail as tool_detail;
pub(crate) use render::ui_chrome;
pub(crate) use render::ui_hover;
pub(crate) use research::card as research_card;
pub(crate) use research::render_view as render_research_view;
pub(crate) use research::run_state as research_runs;
pub(crate) use research::view as research_view;
pub(crate) use state::overlay_state;
pub(crate) use state::state_events;
pub(crate) use state::state_updates;
pub(crate) use tiers::tiers_actions;
pub(crate) use tiers::tiers_input;
pub(crate) use tiers::tiers_render;
pub(crate) use tiers::tiers_state;
pub(crate) use workers::background_fusion;
pub(crate) use workers::render_worker_inspector;
pub(crate) use workers::render_workers;
pub(crate) use workers::worker_display;
pub(crate) use workers::worker_inspector_keys;
pub(crate) use workers::worker_message_lines;
pub(crate) use workers::worker_tree;
pub(crate) use workers::worker_updates;
pub(crate) use workers::workers_rows;

use std::io::{self, IsTerminal};
use std::path::PathBuf;

use acpc_core::{ActiveOrchestration, LocalEventStore};
use uuid::Uuid;

pub(crate) use runner::run_app;

pub(crate) struct AppLaunch {
    pub store: LocalEventStore,
    pub local_cwd: PathBuf,
    pub folder_chosen: bool,
    pub harness_override: Option<String>,
    pub model_override: Option<String>,
    pub resume_id: Option<Uuid>,
    pub open_resume_picker: bool,
    pub orchestration_override: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}

pub(crate) fn should_use_fullscreen(plain: bool) -> bool {
    !plain && io::stdin().is_terminal() && io::stdout().is_terminal()
}
