use std::path::Path;
use std::time::Duration;

use acpc_protocol::approval_mode::ApprovalPolicy;

use super::earlier_conversation::{conversation_beside, with_earlier_conversation};
use super::summary::collect_answer;
use crate::diagnostics::LogFields;
use crate::local_events::LocalEventStore;
use crate::local_events::branch::BranchPoint;
use crate::native_connection::{NativeConnection, NewSession};
use crate::prompts;
use crate::session::{SavedLeadChoices, Session, UnattendedPermission};

const LONGEST_SILENCE: Duration = Duration::from_mins(10);

pub struct SideQuestion<'a> {
    pub store: &'a LocalEventStore,
    pub conversation: Option<BranchPoint>,
    pub harness_id: &'a str,
    pub model_id: Option<&'a str>,
    pub local_cwd: &'a Path,
    pub question: &'a str,
}

pub async fn answer_side_question(
    side: SideQuestion<'_>,
    on_text: impl FnMut(String),
) -> anyhow::Result<String> {
    let registry = side.store.load_registry().await?;
    let harness = registry.harness(side.harness_id)?;
    let wire_cwd = harness.wire_cwd(side.local_cwd)?;
    let date = prompts::current_date();
    let question = prompts::render(
        "handoff/side_question.md",
        prompts::SIDE_QUESTION,
        &[("date", &date), ("question", side.question)],
    )?;
    let conversation = match side.conversation {
        Some(BranchPoint { session, up_to_seq }) => {
            conversation_beside(side.store, session, up_to_seq, question.len()).await?
        }
        None => String::new(),
    };
    let prompt = with_earlier_conversation(&conversation, question.trim())?;
    let connection = NativeConnection::launch(harness, side.local_cwd, false).await?;
    let mut session = connection
        .logged_as(LogFields::new().harness(side.harness_id))
        .new_session(NewSession::in_directory(wire_cwd))
        .await?;
    let choices = SavedLeadChoices {
        store: side.store,
        registry: &registry,
        harness,
        harness_id: side.harness_id,
        model_id: side.model_id,
    };
    let answered = answer_with_choices(&mut session, choices, &prompt, on_text).await;
    session.shutdown().await;
    answered
}

async fn answer_with_choices(
    session: &mut Session,
    choices: SavedLeadChoices<'_>,
    prompt: &str,
    on_text: impl FnMut(String),
) -> anyhow::Result<String> {
    choices
        .apply_with_mode(session, Some(ApprovalPolicy::Manual.as_str()))
        .await?;
    collect_answer(
        session,
        prompt,
        LONGEST_SILENCE,
        UnattendedPermission::AllowReadOnly,
        on_text,
    )
    .await
}
