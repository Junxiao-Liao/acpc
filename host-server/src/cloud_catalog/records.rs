use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectInput {
    pub(super) title: String,
    pub(super) instructions: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChatInput {
    pub(super) title: String,
    pub(super) project_id: Option<Uuid>,
}

#[derive(Serialize)]
pub(super) struct ProjectRecord {
    pub(super) id: Uuid,
    pub(super) title: String,
    pub(super) instructions: String,
    pub(super) created_at_ms: i64,
}

#[derive(Serialize)]
pub(super) struct ChatRecord {
    pub(super) id: Uuid,
    pub(super) project_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) created_at_ms: i64,
}

pub(super) fn valid_title(input: &str) -> Option<String> {
    let title = input.trim();
    if title.is_empty() || title.chars().count() > 200 || title.chars().any(char::is_control) {
        return None;
    }
    Some(title.to_owned())
}
