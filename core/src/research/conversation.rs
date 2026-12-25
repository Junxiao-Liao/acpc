use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use super::instructions::{report_cut, report_for_lead};
use crate::local_events::{LocalEventStore, PromptOfConversation};

pub(super) const REPORT_MESSAGE_PREFIX: &str = "research-";
const REPORT_LIMIT_BYTES: usize = 64 * 1024;

pub async fn prompt_with_reports(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    turn_id: Option<Uuid>,
    text: &str,
) -> String {
    if !carries_reports(text) {
        return text.to_owned();
    }
    match reports_not_told(store, logical_session_id, turn_id).await {
        Ok(reports) if reports.is_empty() => text.to_owned(),
        Ok(reports) => with_reports(&reports, text).unwrap_or_else(|_| text.to_owned()),
        Err(error) => {
            crate::diagnostics::log_error(
                "research",
                "report_not_delivered",
                format!("a research report could not be read for the lead: {error:#}"),
                &crate::diagnostics::LogFields::new(),
            );
            text.to_owned()
        }
    }
}

fn carries_reports(text: &str) -> bool {
    !text.trim_start().starts_with('/')
}

async fn reports_not_told(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    turn_id: Option<Uuid>,
) -> anyhow::Result<Vec<String>> {
    let mut prompts = store.prompts_of_conversation(logical_session_id).await?;
    if turn_id.is_some() {
        prompts.retain(|prompt| prompt.turn_id != turn_id);
    }
    let not_told: Vec<_> = prompts
        .iter()
        .rev()
        .take_while(|prompt| !told_the_lead(prompt))
        .collect();
    let first_run = not_told
        .into_iter()
        .rev()
        .find(|prompt| prompt.research.is_some());
    let Some(first_run) = first_run else {
        return Ok(Vec::new());
    };
    let known_from_start = store.first_harness_bound(logical_session_id).await?;
    let after = known_from_start.unwrap_or_default().max(first_run.seq);
    let head = store.head(logical_session_id).await?;
    store
        .fold_range(
            logical_session_id,
            after,
            head,
            Vec::new(),
            |mut reports, event| {
                reports.extend(report_text(&event.event));
                Ok(reports)
            },
        )
        .await
}

fn told_the_lead(prompt: &PromptOfConversation) -> bool {
    prompt.research.is_none() && !prompt.steered && carries_reports(&prompt.text)
}

fn report_text(event: &Event) -> Option<String> {
    let Event::AgentUpdate { update } = event else {
        return None;
    };
    update
        .get("messageId")
        .and_then(Value::as_str)
        .filter(|id| id.starts_with(REPORT_MESSAGE_PREFIX))?;
    update
        .pointer("/content/text")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn with_reports(reports: &[String], text: &str) -> anyhow::Result<String> {
    let share = REPORT_LIMIT_BYTES / reports.len().max(1);
    let shown = reports
        .iter()
        .map(
            |report| match report.get(..report.floor_char_boundary(share)) {
                Some(start) if start.len() < report.len() => {
                    report_cut().map(|note| format!("{start}\n{note}"))
                }
                _ => Ok(report.clone()),
            },
        )
        .collect::<Result<Vec<_>, _>>()?;
    report_for_lead(&shown.join("\n\n"), text)
}
