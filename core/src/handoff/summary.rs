use std::path::Path;
use std::time::Duration;

use acpc_protocol::handoff::HandoffArtifact;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::sleep;

use super::strings::{SUMMARY_EMPTY, SUMMARY_TIMED_OUT};
use crate::handoff::compile::SUMMARIZE_PREFIX;
use crate::handoff::shorten_characters;
use crate::native_connection::{NativeConnection, NewSession};
use crate::orchestration::AnswerCollector;
use crate::registry::Registry;
use crate::session::Session;

const LONGEST_SILENCE: Duration = Duration::from_secs(60);
const SUMMARY_CHARACTERS: usize = 16_000;

pub(crate) async fn summarize(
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
        .new_session(NewSession::in_directory(wire_cwd))
        .await?;
    let summary = answer_of(&mut session, &prompt).await;
    session.shutdown().await;
    summary
}

async fn answer_of(session: &mut Session, prompt: &str) -> anyhow::Result<String> {
    let (updates, mut received) = mpsc::unbounded_channel::<Value>();
    let mut turn = Box::pin(session.prompt(prompt, async move |update| {
        updates.send(update).map_err(anyhow::Error::from)
    }));
    let mut answer = AnswerCollector::default();
    loop {
        tokio::select! {
            biased;
            update = received.recv() => match update {
                Some(update) => answer.push(&update),
                None => break,
            },
            finished = &mut turn => {
                finished?;
                break;
            }
            () = sleep(LONGEST_SILENCE) => {
                return Err(anyhow!(t!(SUMMARY_TIMED_OUT).to_string()));
            }
        }
    }
    drop(turn);
    while let Ok(update) = received.try_recv() {
        answer.push(&update);
    }
    let mut text = answer
        .into_text()
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect::<String>();
    ensure!(!text.trim().is_empty(), t!(SUMMARY_EMPTY).to_string());
    shorten_characters(&mut text, SUMMARY_CHARACTERS);
    Ok(text)
}
