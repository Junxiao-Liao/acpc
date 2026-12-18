use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
pub(super) struct ChatRecord {
    pub(super) id: Uuid,
    pub(super) project_id: Option<Uuid>,
    pub(super) title: String,
    pub(super) created_at_ms: i64,
}

#[derive(Clone, Serialize)]
pub(super) struct ResearchEvidenceRecord {
    pub(super) id: Uuid,
    pub(super) chat_id: Uuid,
    pub(super) depth: String,
    pub(super) topic: String,
    pub(super) summary: String,
    pub(super) created_at_ms: i64,
}

pub(super) fn valid_title(input: &str) -> Option<String> {
    let title = input.trim();
    if title.is_empty() || title.chars().count() > 200 || title.chars().any(char::is_control) {
        return None;
    }
    Some(title.to_owned())
}

pub(super) fn valid_optional_identifier(input: Option<String>) -> Option<Option<String>> {
    match input {
        None => Some(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Some(None);
            }
            if trimmed.len() > 120 || trimmed.chars().any(char::is_control) {
                return None;
            }
            Some(Some(trimmed.to_owned()))
        }
    }
}

pub(super) fn valid_file_name(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > 120
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}
