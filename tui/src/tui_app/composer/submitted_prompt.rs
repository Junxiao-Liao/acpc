use acpc_core::research::{ResearchCommand, parse_research_command};
use acpc_core::{LiveSession, LocalEventStore};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SubmittedPrompt {
    Message(String),
    Research(String),
}

impl SubmittedPrompt {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Message(text) | Self::Research(text) => text,
        }
    }

    pub(crate) fn into_text(self) -> String {
        match self {
            Self::Message(text) | Self::Research(text) => text,
        }
    }

    pub(crate) async fn submit(
        self,
        live: &LiveSession,
        store: &LocalEventStore,
        logical_session_id: Uuid,
    ) -> anyhow::Result<()> {
        let text = match self {
            Self::Message(text) => text,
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
