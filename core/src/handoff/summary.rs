use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use acpc_protocol::events::Event;
use acpc_protocol::handoff::HandoffArtifact;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;
use uuid::Uuid;

use super::strings::{
    ANSWER_EMPTY, ANSWER_TIMED_OUT, SUMMARY_HANDED_OVER, SUMMARY_MISSING, SUMMARY_NOT_READY,
};
use crate::diagnostics::LogFields;
use crate::handoff::compile::SUMMARIZE_PREFIX;
use crate::handoff::shorten_characters;
use crate::local_events::LocalEventStore;
use crate::native_connection::{NativeConnection, NewSession};
use crate::orchestration::AnswerCollector;
use crate::registry::Registry;
use crate::session::Session;
use crate::session_notice::session_notice;

const LONGEST_SILENCE: Duration = Duration::from_secs(60);
const SUMMARY_CHARACTERS: usize = 16_000;

pub(crate) struct HandoffSummary {
    answer: Arc<OnceLock<Result<String, String>>>,
    is_announced: bool,
    _writing: AbortOnDropHandle<()>,
}

impl HandoffSummary {
    pub(super) fn start(
        registry: Registry,
        local_cwd: PathBuf,
        harness_id: String,
        artifact: HandoffArtifact,
    ) -> Self {
        let answer = Arc::<OnceLock<_>>::default();
        let written = Arc::clone(&answer);
        let writing = tokio::spawn(async move {
            let summary = Box::pin(summarize(&registry, &local_cwd, &harness_id, &artifact)).await;
            let _ = written.set(summary.map_err(|error| format!("{error:#}")));
        });
        Self {
            answer,
            is_announced: false,
            _writing: AbortOnDropHandle::new(writing),
        }
    }
}

impl Session {
    pub(super) async fn take_summary_for_handoff(
        &mut self,
        store: &LocalEventStore,
        logical_session_id: Uuid,
    ) -> anyhow::Result<Option<String>> {
        let Some(summary) = self.summary.as_mut() else {
            return Ok(None);
        };
        let (text, told) = match summary.answer.get() {
            Some(Ok(text)) => (Some(text.clone()), t!(SUMMARY_HANDED_OVER)),
            Some(Err(error)) => (None, t!(SUMMARY_MISSING, error = error)),
            None => (None, t!(SUMMARY_MISSING, error = t!(SUMMARY_NOT_READY))),
        };
        if !std::mem::replace(&mut summary.is_announced, true) {
            let update = session_notice(told);
            store
                .enqueue_update(logical_session_id, Event::AgentUpdate { update })
                .await?;
        }
        Ok(text)
    }
}

async fn summarize(
    registry: &Registry,
    local_cwd: &Path,
    id: &str,
    artifact: &HandoffArtifact,
) -> anyhow::Result<String> {
    let harness = registry.harness(id)?;
    let wire_cwd = harness.wire_cwd(local_cwd)?;
    let prompt = format!("{SUMMARIZE_PREFIX}{}", serde_json::to_string(artifact)?);
    let connection = NativeConnection::launch(harness, local_cwd, false).await?;
    let mut session = connection
        .logged_as(LogFields::new().harness(id))
        .new_session(NewSession::in_directory(wire_cwd))
        .await?;
    let summary = collect_answer(&mut session, &prompt, LONGEST_SILENCE, |_| {}).await;
    session.shutdown().await;
    summary.map(|text| printable_and_short(&text))
}

fn printable_and_short(answer: &str) -> String {
    let mut text = answer
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect::<String>();
    shorten_characters(&mut text, SUMMARY_CHARACTERS);
    text
}

pub(super) async fn collect_answer(
    session: &mut Session,
    prompt: &str,
    longest_silence: Duration,
    mut on_text: impl FnMut(String),
) -> anyhow::Result<String> {
    let (updates, mut received) = mpsc::unbounded_channel::<Value>();
    let mut turn = Box::pin(session.prompt(prompt, async move |update| {
        updates.send(update).map_err(anyhow::Error::from)
    }));
    let mut answer = AnswerCollector::default();
    loop {
        tokio::select! {
            biased;
            update = received.recv() => match update {
                Some(update) => {
                    answer.push(&update);
                    on_text(answer.with_text(str::to_owned));
                }
                None => break,
            },
            finished = &mut turn => {
                finished?;
                break;
            }
            () = sleep(longest_silence) => {
                let minutes = longest_silence.as_secs() / 60;
                return Err(anyhow!(t!(ANSWER_TIMED_OUT, minutes = minutes).to_string()));
            }
        }
    }
    drop(turn);
    while let Ok(update) = received.try_recv() {
        answer.push(&update);
    }
    let text = answer.into_text();
    ensure!(!text.trim().is_empty(), t!(ANSWER_EMPTY).to_string());
    Ok(text)
}
