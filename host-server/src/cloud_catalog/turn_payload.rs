use serde_json::json;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::context::Exchange;
use crate::cloud_catalog::strings::HOSTED_PROMPT_TEMPLATE_INVALID;
use axum::http::StatusCode;

const TURN_WRAPPER: &str = include_str!("../../prompts/cloud/turn_wrapper.md");
const TURN_WRAPPER_WITH_FILES: &str =
    include_str!("../../prompts/cloud/turn_wrapper_with_files.md");

pub(super) fn build(
    instructions: &str,
    notes: &[(String, String)],
    summary: Option<&str>,
    exchanges: &[Exchange],
    text: &str,
) -> Result<String, ApiError> {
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
    let (source, template, payload) = if reference_files.is_empty() {
        (
            "cloud/turn_wrapper.md",
            TURN_WRAPPER,
            json!({"project_instructions":instructions,"conversation_summary":summary,"history":history,"message":text}),
        )
    } else {
        (
            "cloud/turn_wrapper_with_files.md",
            TURN_WRAPPER_WITH_FILES,
            json!({"project_instructions":instructions,"reference_files":reference_files,"conversation_summary":summary,"history":history,"message":text}),
        )
    };
    let payload = serde_json::to_string(&payload).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            HOSTED_PROMPT_TEMPLATE_INVALID,
        )
    })?;
    acpc_core::prompts::render(source, template, &[("payload", &payload)]).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            HOSTED_PROMPT_TEMPLATE_INVALID,
        )
    })
}
