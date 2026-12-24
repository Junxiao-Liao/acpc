use acpc_protocol::handoff::HandoffDecision;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::orchestration::control::RuntimeOrchestration;

const SESSION_CONTEXT_BRIEF_LIMIT_BYTES: usize = 2 * 1024;
const DECISION_LIMIT: usize = 4;
const ANSWER_LIMIT: usize = 2;

pub(crate) async fn session_context_brief(config: &RuntimeOrchestration) -> Option<String> {
    let enabled = config
        .store
        .load_settings()
        .await
        .map_or(true, |settings| settings.delegation_include_session_brief);
    if !enabled {
        return None;
    }
    let root = Uuid::parse_str(&config.root_scope).ok()?;
    let facts = config.store.handoff_facts(root).await.ok()?.flushed();
    render_context_brief(facts.objective.as_deref(), &facts.decisions)
}

fn render_context_brief(
    objective: Option<&str>,
    decisions: &[HandoffDecision],
) -> Option<String> {
    let answered = decisions
        .iter()
        .filter(|decision| decision.outcome == "accepted" && !decision.answers.is_empty())
        .collect::<Vec<_>>();
    if objective.is_none_or(|text| text.trim().is_empty()) && answered.is_empty() {
        return None;
    }
    let max_decisions = answered.len().min(DECISION_LIMIT);
    for count in (0..=max_decisions).rev() {
        for width in [160usize, 112, 80, 56, 36] {
            let payload = brief_payload(objective, &answered, count, width);
            let Ok(rendered) = crate::prompts::render(
                "delegation/session_context_brief.md",
                crate::prompts::SESSION_CONTEXT_BRIEF,
                &[("context", payload.as_str())],
            ) else {
                return None;
            };
            if rendered.len() <= SESSION_CONTEXT_BRIEF_LIMIT_BYTES {
                return Some(rendered);
            }
        }
    }
    None
}

fn brief_payload(
    objective: Option<&str>,
    decisions: &[&HandoffDecision],
    count: usize,
    width: usize,
) -> String {
    let objective = objective.map(|text| bounded_text(text, width.saturating_mul(2)));
    let start = decisions.len().saturating_sub(count);
    let decisions = decisions
        .get(start..)
        .unwrap_or(&[])
        .iter()
        .map(|decision| decision_json(decision, width))
        .collect::<Vec<_>>();
    serde_json::to_string(&json!({
        "objective": objective,
        "decisions": decisions,
    }))
    .unwrap_or_default()
    .replace('<', "\\u003c")
}

fn decision_json(decision: &HandoffDecision, width: usize) -> Value {
    let mut item = Map::new();
    if !decision.prompt.is_empty() {
        item.insert(
            "prompt".to_owned(),
            Value::String(bounded_text(&decision.prompt, width)),
        );
    }
    item.insert(
        "outcome".to_owned(),
        Value::String(decision.outcome.clone()),
    );
    item.insert(
        "answers".to_owned(),
        Value::Array(
            decision
                .answers
                .iter()
                .take(ANSWER_LIMIT)
                .map(|answer| {
                    let mut value = Map::new();
                    value.insert(
                        "question".to_owned(),
                        Value::String(bounded_text(&answer.question, width)),
                    );
                    value.insert(
                        "answer".to_owned(),
                        Value::String(bounded_text(&answer.answer, width.saturating_mul(2))),
                    );
                    if let Some(note) = answer.note.as_deref() {
                        value.insert(
                            "note".to_owned(),
                            Value::String(bounded_text(note, width)),
                        );
                    }
                    Value::Object(value)
                })
                .collect(),
        ),
    );
    Value::Object(item)
}

fn bounded_text(text: &str, max: usize) -> String {
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}
