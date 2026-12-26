use acpc_protocol::orchestration::{ResearchDepth, ResearchRequest};
use uuid::Uuid;

use super::earlier_run::continue_research;
use crate::local_events::LocalEventStore;

pub const RESEARCH_COMMAND: &str = "/deep-research";
const DEEP_FLAG: &str = "--deep";
const CONTINUE_FLAG: &str = "--continue";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchCommand {
    Start {
        request: ResearchRequest,
        question: String,
    },
    Continue {
        instruction: String,
    },
    Incomplete,
}

impl ResearchCommand {
    pub async fn request(
        self,
        store: &LocalEventStore,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Option<(ResearchRequest, String)>> {
        match self {
            Self::Start { request, question } => Ok(Some((request, question))),
            Self::Continue { instruction } => {
                continue_research(store, logical_session_id, instruction)
                    .await
                    .map(Some)
            }
            Self::Incomplete => Ok(None),
        }
    }
}

pub fn parse_research_command(text: &str) -> Option<ResearchCommand> {
    let rest = text.trim().strip_prefix(RESEARCH_COMMAND)?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    let (first, others) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    if first == CONTINUE_FLAG {
        return Some(ResearchCommand::Continue {
            instruction: others.trim().to_owned(),
        });
    }
    let (depth, question) = if first == DEEP_FLAG {
        (ResearchDepth::Deep, others.trim())
    } else {
        (ResearchDepth::Standard, rest)
    };
    if question.is_empty() || question.starts_with("--") {
        return Some(ResearchCommand::Incomplete);
    }
    Some(ResearchCommand::Start {
        request: ResearchRequest {
            depth,
            continues: None,
        },
        question: question.to_owned(),
    })
}

pub(crate) fn research_command_line(request: &ResearchRequest, question: &str) -> String {
    let flag = match (request.continues, request.depth) {
        (Some(_), _) => format!("{CONTINUE_FLAG} "),
        (None, ResearchDepth::Deep) => format!("{DEEP_FLAG} "),
        (None, ResearchDepth::Standard) => String::new(),
    };
    format!("{RESEARCH_COMMAND} {flag}{question}")
}
