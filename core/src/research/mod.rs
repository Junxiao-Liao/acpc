mod command;
mod instructions;
mod limits;
mod report;
mod run;
mod seat;
mod seen;
mod state;
mod strings;
mod tools;

pub(crate) const RESEARCH_SCOPE: &str = "research:";

pub use command::{RESEARCH_COMMAND, ResearchCommand, parse_research_command};
pub(crate) use instructions::{no_edits, research_instructions, time_nearly_up};
pub use run::{ResearchEnd, ResearchTurn, research_delegation, run_research};
pub(crate) use seat::{ResearchHandle, ResearchRole, ResearchSeat};
pub(crate) use tools::{research_server_instructions, research_tool_definitions};
