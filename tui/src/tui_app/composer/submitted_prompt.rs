use acpc_core::research::{ResearchCommand, parse_research_command};
use acpc_core::{LiveSession, LocalEventStore};
use acpc_protocol::capabilities::SessionControls;
use uuid::Uuid;

use crate::tui_app::commands::is_unknown_command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SubmittedPrompt {
    Message(String),
    TypedCommand(String),
    Research(String),
}

pub(crate) fn join_messages(prompts: Vec<SubmittedPrompt>) -> Vec<SubmittedPrompt> {
    let is_plain = |text: &str| !text.starts_with('/');
    let mut joined: Vec<SubmittedPrompt> = Vec::new();
    for prompt in prompts {
        match (joined.last_mut(), prompt) {
            (Some(SubmittedPrompt::Message(earlier)), SubmittedPrompt::Message(text))
                if is_plain(earlier) && is_plain(&text) =>
            {
                earlier.push_str("\n\n");
                earlier.push_str(&text);
            }
            (_, prompt) => joined.push(prompt),
        }
    }
    joined
}

impl SubmittedPrompt {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Message(text) | Self::TypedCommand(text) | Self::Research(text) => text,
        }
    }

    pub(crate) fn into_text(self) -> String {
        match self {
            Self::Message(text) | Self::TypedCommand(text) | Self::Research(text) => text,
        }
    }

    pub(crate) fn is_unknown_to(&self, controls: &SessionControls) -> bool {
        matches!(self, Self::TypedCommand(line) if is_unknown_command(line, controls))
    }

    pub(crate) async fn submit(
        self,
        live: &LiveSession,
        store: &LocalEventStore,
        logical_session_id: Uuid,
    ) -> anyhow::Result<()> {
        let text = match self {
            Self::Message(text) | Self::TypedCommand(text) => text,
            Self::Research(line) => {
                let command = parse_research_command(&line).unwrap_or(ResearchCommand::Incomplete);
                if let Some((request, question)) =
                    command.request(store, logical_session_id).await?
                {
                    live.submit_prompt(question, Some(request)).await?;
                }
                return Ok(());
            }
        };
        live.submit(text).await.map(|_| ())
    }
}
