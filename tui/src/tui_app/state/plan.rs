use serde_json::Value;

use crate::tui_app::state::{PlanStep, TranscriptItem, TuiState};

pub(super) fn apply_plan(state: &mut TuiState, update: &Value) {
    let steps = plan_steps(update);
    let earlier = state
        .streaming
        .transcript
        .iter()
        .rposition(|row| matches!(row, TranscriptItem::User(_) | TranscriptItem::Plan(_)));
    match earlier.and_then(|index| Some((index, state.streaming.transcript.get(index)?))) {
        Some((_, TranscriptItem::Plan(shown))) if *shown == steps => return,
        Some((index, TranscriptItem::Plan(_))) => {
            state.remove_transcript_item(index);
        }
        _ => {}
    }
    if !steps.is_empty() {
        state.flush_streaming();
        state.push_row(TranscriptItem::Plan(steps));
    }
}

pub(crate) fn plan_steps(update: &Value) -> Vec<PlanStep> {
    let Some(plan) = update.get("plan") else {
        return Vec::new();
    };
    if let Some(markdown) = plan.get("content").and_then(Value::as_str) {
        return markdown
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| PlanStep {
                text: line.to_owned(),
                status: String::new(),
            })
            .collect();
    }
    let entries = plan.get("entries").and_then(Value::as_array);
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let field = |name: &str| entry.get(name).and_then(Value::as_str);
            Some(PlanStep {
                text: field("content")?.to_owned(),
                status: field("status").unwrap_or("pending").to_owned(),
            })
        })
        .collect()
}
