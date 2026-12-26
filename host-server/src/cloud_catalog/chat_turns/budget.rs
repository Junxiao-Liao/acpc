use axum::http::StatusCode;

use crate::ApiError;
use crate::cloud_catalog::strings::{
    CONFIGURED_MODEL_TOKENIZER_UNSUPPORTED, HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
};
use crate::hosted_runtime::ModelBudget;

const LONGEST_TOKEN_BYTES: usize = 128;

pub(crate) fn token_room(budget: &ModelBudget) -> usize {
    budget.context_tokens.saturating_sub(budget.reserve_tokens)
}

pub(crate) async fn count_tokens(budget: &ModelBudget, text: &str) -> Result<usize, ApiError> {
    let tokenizer = match budget.tokenizer.as_str() {
        "cl100k_base" => tiktoken_rs::cl100k_base_singleton,
        "o200k_base" => tiktoken_rs::o200k_base_singleton,
        _ => return Err(tokenizer_error()),
    };
    let text = text.to_owned();
    tokio::task::spawn_blocking(move || tokenizer().encode_ordinary(&text).len())
        .await
        .map_err(|_| crate::cloud_catalog::store::unavailable())
}

pub(crate) async fn fits(budget: &ModelBudget, text: &str) -> Result<bool, ApiError> {
    let room = token_room(budget);
    if text.len() <= room {
        return Ok(true);
    }
    let is_surely_longer = text.len() > room.saturating_mul(LONGEST_TOKEN_BYTES);
    Ok(!is_surely_longer && count_tokens(budget, text).await? <= room)
}

pub(crate) async fn ensure_fits(budget: &ModelBudget, text: &str) -> Result<(), ApiError> {
    if fits(budget, text).await? {
        return Ok(());
    }
    Err(ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
    ))
}

fn tokenizer_error() -> ApiError {
    ApiError(StatusCode::CONFLICT, CONFIGURED_MODEL_TOKENIZER_UNSUPPORTED)
}
