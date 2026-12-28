mod budget;
mod compile;
mod side_question;
mod strings;
mod summary;
mod switch_session;
pub(crate) mod workspace_git;

pub(crate) use budget::{keep_unfinished_first, shorten_characters};
pub use compile::{compile_handoff, format_handoff};

pub struct HandoffSource<'a> {
    pub harness_id: &'a str,
    pub is_local: bool,
}

pub use side_question::{SideQuestion, answer_side_question};
pub use switch_session::{SwitchContext, prepare_switch, start_handoff_session};
pub(crate) use switch_session::{record_switch, stage_switch, start_from_history};
