use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::research::ResearchQuestion;

pub const RESEARCH_UPDATE: &str = "research_update";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchUpdate {
    pub turn_id: Uuid,
    #[serde(flatten)]
    pub part: ResearchPart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum ResearchPart {
    Plan {
        questions: Vec<ResearchQuestion>,
    },
    Passage(ResearchPassage),
    Activity {
        id: String,
        kind: ResearchActivityKind,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worker: Option<String>,
    },
    Step {
        step: ResearchStep,
    },
    Report {
        title: String,
        message_id: String,
        citations: Vec<ResearchCitation>,
        uncited_paragraphs: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked_by: Option<CheckingAgent>,
    },
    End {
        reason: ResearchEndReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        searches: usize,
        pages: usize,
        passages: usize,
        elapsed_ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchPassage {
    pub id: String,
    pub url: String,
    pub title: String,
    pub excerpt: String,
    pub origin: PassageOrigin,
}

impl ResearchPassage {
    pub fn page(&self) -> &str {
        self.url
            .split_once('#')
            .map_or(self.url.as_str(), |(page, _)| page)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassageOrigin {
    ToolOutput,
    ToolUrl,
    Unseen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResearchActivityKind {
    Search,
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResearchStep {
    Research,
    Write,
    Check,
    Repair,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchCitation {
    pub source: usize,
    pub passage: String,
    pub state: CitationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitationState {
    Supported,
    NotSupported,
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckingAgent {
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResearchEndReason {
    Completed,
    TimeLimit,
    NoWebAccess,
    Stopped,
    Failed,
}

impl ResearchUpdate {
    pub fn to_update(&self) -> Value {
        let mut update = json!(self);
        if let Some(fields) = update.as_object_mut() {
            fields.insert("sessionUpdate".to_owned(), json!(RESEARCH_UPDATE));
        }
        update
    }

    pub fn from_update(update: &Value) -> Option<Self> {
        (update.get("sessionUpdate").and_then(Value::as_str) == Some(RESEARCH_UPDATE))
            .then(|| Self::deserialize(update).ok())
            .flatten()
    }
}
