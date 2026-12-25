use acpc_protocol::orchestration::{ResearchDepth, ResearchRequest};

pub const RESEARCH_COMMAND: &str = "/deep-research";
const DEEP_FLAG: &str = "--deep";

#[derive(Debug, PartialEq, Eq)]
pub enum ResearchCommand {
    Start {
        request: ResearchRequest,
        question: String,
    },
    Incomplete,
}

pub fn parse_research_command(text: &str) -> Option<ResearchCommand> {
    let rest = text.trim().strip_prefix(RESEARCH_COMMAND)?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    let (first, others) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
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
