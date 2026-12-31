use serde::Serialize;
use serde_json::{Map, Value};

use super::requests::{
    operation_object, optional_strings, optional_u64, reject_unknown_keys, required_string,
    valid_text,
};

pub const BOARD_NAME_LIMIT_BYTES: usize = 32;
pub const BOARD_POST_LIMIT_BYTES: usize = 2 * 1024;
pub const LEAD_ON_BOARD: &str = "lead";
pub const USER_ON_BOARD: &str = "user";
const MEMBER_NAME_LIMIT_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum BoardOperation {
    Post {
        text: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        to: Vec<String>,
    },
    Read {
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
}

impl BoardOperation {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Post { .. } => "post",
            Self::Read { .. } => "read_board",
        }
    }
}

pub(super) fn parse_board_operation(
    operation: &str,
    arguments: &Value,
) -> Option<Result<BoardOperation, String>> {
    let parse = match operation {
        "post" => parse_post,
        "read_board" => parse_read,
        _ => return None,
    };
    Some(operation_object(operation, arguments).and_then(|object| parse(operation, object)))
}

fn parse_post(operation: &str, object: &Map<String, Value>) -> Result<BoardOperation, String> {
    reject_unknown_keys(object, &["text", "to"], operation)?;
    let text = required_string(object, operation, "text")?;
    validate_board_post(&text)?;
    let to = optional_strings(object, operation, "to")?.unwrap_or_default();
    if to
        .iter()
        .any(|name| !valid_text(name, MEMBER_NAME_LIMIT_BYTES))
    {
        return Err(format!("{operation} key 'to' must hold names of members"));
    }
    Ok(BoardOperation::Post { text, to })
}

fn parse_read(operation: &str, object: &Map<String, Value>) -> Result<BoardOperation, String> {
    reject_unknown_keys(object, &["after"], operation)?;
    let after = optional_u64(object, operation, "after")?;
    Ok(BoardOperation::Read { after })
}

pub fn validate_board_post(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("text must be a non-empty string".to_owned());
    }
    if text.len() > BOARD_POST_LIMIT_BYTES {
        return Err(format!(
            "post is {} bytes long; {BOARD_POST_LIMIT_BYTES} is the most. Shorten it or name a file",
            text.len()
        ));
    }
    Ok(())
}

pub(super) fn validate_board_name(name: Option<&str>) -> Result<(), String> {
    if name.is_none_or(|name| valid_text(name, BOARD_NAME_LIMIT_BYTES)) {
        return Ok(());
    }
    Err(format!(
        "board must be a non-empty name of at most {BOARD_NAME_LIMIT_BYTES} bytes without control characters"
    ))
}
