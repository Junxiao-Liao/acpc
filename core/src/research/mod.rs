mod added_text;
mod checker;
mod command;
mod conversation;
mod earlier_run;
mod instructions;
mod limits;
mod report;
mod review;
mod run;
mod seat;
mod seen;
mod state;
mod statements;
mod strings;
mod tools;

pub const RESEARCH_SCOPE: &str = "research:";

pub(crate) use added_text::{Added, AddedText, take_from_events};
pub(crate) use checker::ResearchLead;
pub use command::{
    RESEARCH_COMMAND, ResearchCommand, parse_research_command, research_command_line,
};
pub use conversation::REPORT_MESSAGE_PREFIX;
pub(crate) use conversation::prompt_with_reports;
pub(crate) use earlier_run::continued_question;
pub(crate) use instructions::{no_edits, no_tools, research_instructions, time_nearly_up};
pub use run::{
    LEAD_LABEL, ResearchEnd, ResearchTurn, agents_beside_lead, research_lead, run_research,
    turn_outcome,
};
pub(crate) use seat::{ResearchHandle, ResearchRole, ResearchSeat};
pub(crate) use tools::{research_server_instructions, research_tool_definitions};
