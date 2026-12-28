use std::path::Path;
use std::time::Duration;

use acpc_protocol::approval_mode::ApprovalPolicy;
use uuid::Uuid;

use super::summary::collect_answer;
use crate::local_events::LocalEventStore;
use crate::local_events::conversation_text::{
    DEFAULT_PREFIX_BUDGET_CHARS, compile_verbatim_prefix,
};
use crate::local_events::lineage::ForkPoint;
use crate::native_connection::{NativeConnection, NewSession};
use crate::prompts;
use crate::session::{SavedLeadChoices, Session};

const LONGEST_SILENCE: Duration = Duration::from_mins(10);

pub struct SideQuestion<'a> {
    pub store: &'a LocalEventStore,
    pub conversation: Option<Uuid>,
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
    let conversation = conversation_so_far(side.store, side.conversation).await?;
    let prompt = prompts::render(
        "handoff/side_question.md",
        prompts::SIDE_QUESTION,
        &[("conversation", &conversation), ("question", side.question)],
    )?;
    let connection = NativeConnection::launch(harness, side.local_cwd, false).await?;
    let mut session = connection
        .new_session(NewSession::in_directory(wire_cwd))
        .await?;
    let choices = SavedLeadChoices {
        store: side.store,
        registry: &registry,
        harness,
        harness_id: side.harness_id,
        model_id: side.model_id,
    };
    let answered = answer_with_choices(&mut session, choices, prompt.trim(), on_text).await;
    session.shutdown().await;
    answered
}

async fn conversation_so_far(
    store: &LocalEventStore,
    conversation: Option<Uuid>,
) -> anyhow::Result<String> {
    let Some(session) = conversation else {
        return Ok(String::new());
    };
    let point = ForkPoint {
        session,
        up_to_seq: store.head(session).await?,
    };
    compile_verbatim_prefix(store, point, DEFAULT_PREFIX_BUDGET_CHARS).await
}

async fn answer_with_choices(
    session: &mut Session,
    choices: SavedLeadChoices<'_>,
    prompt: &str,
    on_text: impl FnMut(String),
) -> anyhow::Result<String> {
    choices.apply(session).await?;
    session
        .set_mode_or_manual_fallback(ApprovalPolicy::Manual.as_str())
        .await?;
    collect_answer(session, prompt, LONGEST_SILENCE, on_text).await
}
