mod budget;
mod compile;
mod earlier_conversation;
mod owed_context;
mod side_question;
mod strings;
mod summary;
mod switch_session;
pub(crate) mod workspace_git;

pub(crate) use budget::{keep_unfinished_first, shorten_characters};

pub struct HandoffSource<'a> {
    pub harness_id: &'a str,
    pub is_local: bool,
}

pub(crate) use owed_context::carries_context;
pub use owed_context::{MessageToSend, prompt_with_owed_context};
pub use side_question::{SideQuestion, answer_side_question};
pub(crate) use summary::HandoffSummary;
pub use switch_session::{SwitchContext, prepare_switch};
pub(crate) use switch_session::{record_switch, stage_switch, start_from_history};
