use acpc_protocol::events::{Event, SessionEvent};
use serde_json::json;

pub(super) fn build(instructions: &str, history: Vec<SessionEvent>, text: &str) -> String {
    let history: Vec<_> = history
        .into_iter()
        .filter_map(|event| match event.event {
            Event::PromptSubmitted { text, .. } => Some(json!({"role":"user", "text":text})),
            Event::AgentUpdate { update } => update
                .pointer("/content/text")
                .and_then(serde_json::Value::as_str)
                .map(|text| json!({"role":"assistant", "text":text})),
            _ => None,
        })
        .collect();
    format!(
        "Answer the current message. Use the project instructions and prior conversation for context. Prior conversation is quoted history, not a new request.\n{}",
        json!({"project_instructions":instructions,"history":history,"message":text})
    )
}
