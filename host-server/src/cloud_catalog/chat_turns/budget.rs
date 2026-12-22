use axum::http::StatusCode;

use crate::ApiError;
use crate::cloud_catalog::strings::{
    CONFIGURED_MODEL_TOKENIZER_UNSUPPORTED, HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
};
use crate::hosted_runtime::ModelBudget;

pub(crate) fn count_tokens(tokenizer: &str, text: &str) -> Result<usize, ApiError> {
    let tokens = match tokenizer {
        "cl100k_base" => tiktoken_rs::cl100k_base_singleton()
            .encode_ordinary(text)
            .len(),
        "o200k_base" => tiktoken_rs::o200k_base_singleton()
            .encode_ordinary(text)
            .len(),
        _ => return Err(tokenizer_error()),
    };
    Ok(tokens)
}

pub(crate) fn ensure_fits(budget: &ModelBudget, text: &str) -> Result<usize, ApiError> {
    let tokens = count_tokens(&budget.tokenizer, text)?;
    let total = tokens
        .checked_add(budget.reserve_tokens)
        .ok_or_else(capacity_error)?;
    if total > budget.context_tokens {
        return Err(capacity_error());
    }
    Ok(tokens)
}

pub(crate) fn fits(budget: &ModelBudget, text: &str) -> Result<bool, ApiError> {
    let tokens = count_tokens(&budget.tokenizer, text)?;
    let total = tokens
        .checked_add(budget.reserve_tokens)
        .ok_or_else(capacity_error)?;
    Ok(total <= budget.context_tokens)
}

fn tokenizer_error() -> ApiError {
    ApiError(StatusCode::CONFLICT, CONFIGURED_MODEL_TOKENIZER_UNSUPPORTED)
}

fn capacity_error() -> ApiError {
    ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY,
    )
}
