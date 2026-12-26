use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::strings::{FILE_IS_EMPTY, FILE_TOO_LONG, INSTRUCTIONS_TOO_LONG, NOT_A_TEXT};
use crate::ApiError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectInput {
    pub(super) title: String,
    pub(super) instructions: Option<String>,
    #[serde(default)]
    pub(super) default_harness: Option<String>,
    #[serde(default)]
    pub(super) default_model: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectUpdateInput {
    pub(super) instructions: Option<String>,
    pub(super) default_harness: Option<Option<String>>,
    pub(super) default_model: Option<Option<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectFileInput {
    pub(super) name: String,
    pub(super) content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChatInput {
    pub(super) id: Option<Uuid>,
    pub(super) title: String,
    pub(super) project_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChatSwitchInput {
    pub(super) harness: String,
    pub(super) model: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChatEffortInput {
    pub(super) thought_level: String,
}

#[derive(Serialize)]
pub(super) struct ProjectRecord {
    pub(super) id: Uuid,
    pub(super) title: String,
    pub(super) instructions: String,
    pub(super) created_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default_harness: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default_model: Option<String>,
}

#[derive(Serialize)]
pub(super) struct ProjectFileRecord {
    pub(super) id: Uuid,
    pub(super) project_id: Uuid,
    pub(super) name: String,
    pub(super) content: String,
    pub(super) created_at_ms: i64,
}

#[derive(Serialize)]
pub(super) struct ProjectFileEntry {
    pub(super) id: Uuid,
    pub(super) project_id: Uuid,
    pub(super) name: String,
    pub(super) created_at_ms: i64,
}

#[derive(Serialize)]
pub(super) struct ChatRecord {
    pub(super) id: Uuid,
    pub(super) project_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) created_at_ms: i64,
}

const LONGEST_TITLE_CHARACTERS: usize = 1000;
const LONGEST_NAME_BYTES: usize = 1024;
const LONGEST_INSTRUCTIONS_BYTES: usize = 256 * 1024;
const LONGEST_FILE_BYTES: usize = 1024 * 1024;

pub(super) fn valid_title(input: &str) -> Option<String> {
    let title = input.trim();
    let is_valid = !title.is_empty()
        && title.chars().count() <= LONGEST_TITLE_CHARACTERS
        && !title.chars().any(char::is_control);
    is_valid.then(|| title.to_owned())
}

pub(super) fn valid_name(input: &str) -> Option<String> {
    let name = input.trim();
    let is_valid =
        !name.is_empty() && name.len() <= LONGEST_NAME_BYTES && !name.chars().any(char::is_control);
    is_valid.then(|| name.to_owned())
}

pub(super) fn valid_instructions(instructions: String) -> Result<String, ApiError> {
    if instructions.len() > LONGEST_INSTRUCTIONS_BYTES {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            INSTRUCTIONS_TOO_LONG,
        ));
    }
    without_zero_bytes(instructions)
}

pub(super) fn valid_file_content(content: String) -> Result<String, ApiError> {
    if content.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, FILE_IS_EMPTY));
    }
    if content.len() > LONGEST_FILE_BYTES {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, FILE_TOO_LONG));
    }
    without_zero_bytes(content)
}

fn without_zero_bytes(text: String) -> Result<String, ApiError> {
    if text.contains('\0') {
        return Err(ApiError(StatusCode::BAD_REQUEST, NOT_A_TEXT));
    }
    Ok(text)
}

pub(super) fn valid_optional_identifier(input: Option<String>) -> Option<Option<String>> {
    match input {
        None => Some(None),
        Some(raw) => {
            if raw.trim().is_empty() {
                return Some(None);
            }
            valid_name(&raw).map(Some)
        }
    }
}
