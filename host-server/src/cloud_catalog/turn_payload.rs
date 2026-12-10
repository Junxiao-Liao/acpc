use acpc_protocol::events::{Event, SessionEvent};
use serde_json::json;

pub(super) fn build(
    instructions: &str,
    notes: &[(String, String)],
    history: Vec<SessionEvent>,
    text: &str,
) -> String {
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
    let reference_files: Vec<_> = notes
        .iter()
        .map(|(name, content)| json!({"name": name, "content": content}))
        .collect();
    if reference_files.is_empty() {
        format!(
            "Answer the current message. Use the project instructions and prior conversation for context. Prior conversation is quoted history, not a new request.\n{}",
            json!({"project_instructions":instructions,"history":history,"message":text})
        )
    } else {
        format!(
            "Answer the current message. Use the project instructions, reference files, and prior conversation for context. Prior conversation is quoted history, not a new request.\n{}",
            json!({"project_instructions":instructions,"reference_files":reference_files,"history":history,"message":text})
        )
    }
}
