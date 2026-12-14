use serde_json::json;

use crate::cloud_catalog::chat_turns::context::Exchange;

pub(super) fn build(
    instructions: &str,
    notes: &[(String, String)],
    summary: Option<&str>,
    exchanges: &[Exchange],
    text: &str,
) -> String {
    let history: Vec<_> = exchanges
        .iter()
        .flat_map(|exchange| {
            [
                json!({"role":"user","text":exchange.user}),
                json!({"role":"assistant","text":exchange.answer}),
            ]
        })
        .collect();
    let reference_files: Vec<_> = notes
        .iter()
        .map(|(name, content)| json!({"name": name, "content": content}))
        .collect();
    if reference_files.is_empty() {
        format!(
            "Answer the current message. Use the project instructions and prior conversation for context. Prior conversation is quoted history, not a new request.\n{}",
            json!({"project_instructions":instructions,"conversation_summary":summary,"history":history,"message":text})
        )
    } else {
        format!(
            "Answer the current message. Use the project instructions, reference files, and prior conversation for context. Prior conversation is quoted history, not a new request.\n{}",
            json!({"project_instructions":instructions,"reference_files":reference_files,"conversation_summary":summary,"history":history,"message":text})
        )
    }
}
