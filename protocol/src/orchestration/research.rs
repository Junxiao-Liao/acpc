use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::requests::{operation_object, reject_unknown_keys, required_string, valid_text};

pub const RESEARCH_QUESTION_LIMIT: usize = 12;
pub const RESEARCH_QUESTION_LIMIT_BYTES: usize = 300;
pub const RESEARCH_URL_LIMIT_BYTES: usize = 1024;
pub const RESEARCH_TITLE_LIMIT_BYTES: usize = 200;
pub const RESEARCH_EXCERPT_LIMIT_BYTES: usize = 1200;
pub const RESEARCH_REPORT_LIMIT_BYTES: usize = 48 * 1024;
pub const NO_WEB_ACCESS_LIMIT_BYTES: usize = 300;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResearchDepth {
    #[default]
    Standard,
    Deep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchRequest {
    pub depth: ResearchDepth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionState {
    Open,
    Answered,
    Unanswered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchQuestion {
    pub text: String,
    pub state: QuestionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ResearchOperation {
    SetPlan {
        questions: Vec<ResearchQuestion>,
    },
    SavePassage {
        url: String,
        title: String,
        excerpt: String,
    },
    PublishReport {
        title: String,
        body: String,
    },
    NoWebAccess {
        #[serde(rename = "no_web_access")]
        reason: String,
    },
}

impl ResearchOperation {
    pub fn action(&self) -> &'static str {
        match self {
            Self::SetPlan { .. } => "set_plan",
            Self::SavePassage { .. } => "save_passage",
            Self::PublishReport { .. } | Self::NoWebAccess { .. } => "publish_report",
        }
    }

    pub fn map_text(self, change: impl Fn(&str) -> String) -> Self {
        match self {
            Self::SetPlan { questions } => Self::SetPlan {
                questions: questions
                    .into_iter()
                    .map(|question| ResearchQuestion {
                        text: change(&question.text),
                        ..question
                    })
                    .collect(),
            },
            Self::SavePassage {
                url,
                title,
                excerpt,
            } => Self::SavePassage {
                url: change(&url),
                title: change(&title),
                excerpt: change(&excerpt),
            },
            Self::PublishReport { title, body } => Self::PublishReport {
                title: change(&title),
                body: change(&body),
            },
            Self::NoWebAccess { reason } => Self::NoWebAccess {
                reason: change(&reason),
            },
        }
    }
}

pub(super) fn parse_research_operation(
    operation: &str,
    arguments: &Value,
) -> Option<Result<ResearchOperation, String>> {
    let parse = match operation {
        "set_plan" => parse_plan,
        "save_passage" => parse_passage,
        "publish_report" => parse_report,
        _ => return None,
    };
    Some(operation_object(operation, arguments).and_then(|object| parse(operation, object)))
}

fn parse_plan(operation: &str, object: &Map<String, Value>) -> Result<ResearchOperation, String> {
    reject_unknown_keys(object, &["questions"], operation)?;
    let questions = object
        .get("questions")
        .cloned()
        .and_then(|value| serde_json::from_value::<Vec<ResearchQuestion>>(value).ok())
        .filter(|questions| (1..=RESEARCH_QUESTION_LIMIT).contains(&questions.len()))
        .ok_or_else(|| {
            format!(
                "{operation} key 'questions' must be an array of 1 to {RESEARCH_QUESTION_LIMIT} objects with 'text' and 'state' (open, answered or unanswered)"
            )
        })?;
    questions
        .into_iter()
        .map(|question| {
            one_line(
                operation,
                "text",
                &question.text,
                RESEARCH_QUESTION_LIMIT_BYTES,
            )
            .map(|text| ResearchQuestion { text, ..question })
        })
        .collect::<Result<_, _>>()
        .map(|questions| ResearchOperation::SetPlan { questions })
}

fn parse_passage(
    operation: &str,
    object: &Map<String, Value>,
) -> Result<ResearchOperation, String> {
    reject_unknown_keys(object, &["url", "title", "excerpt"], operation)?;
    let url = required_string(object, operation, "url")?.trim().to_owned();
    if !valid_text(&url, RESEARCH_URL_LIMIT_BYTES)
        || url.contains(char::is_whitespace)
        || !is_web_url(&url)
    {
        return Err(format!(
            "{operation} key 'url' must be an http or https address of at most {RESEARCH_URL_LIMIT_BYTES} bytes"
        ));
    }
    let title = required_string(object, operation, "title")?;
    let title = one_line(operation, "title", &title, RESEARCH_TITLE_LIMIT_BYTES)?;
    let excerpt = long_text(object, operation, "excerpt", RESEARCH_EXCERPT_LIMIT_BYTES)?;
    Ok(ResearchOperation::SavePassage {
        url,
        title,
        excerpt,
    })
}

fn parse_report(operation: &str, object: &Map<String, Value>) -> Result<ResearchOperation, String> {
    reject_unknown_keys(object, &["title", "body", "no_web_access"], operation)?;
    if object.contains_key("no_web_access") {
        if object.len() > 1 {
            return Err(format!(
                "{operation} takes 'title' and 'body', or only 'no_web_access'"
            ));
        }
        let reason = required_string(object, operation, "no_web_access")?;
        return one_line(
            operation,
            "no_web_access",
            &reason,
            NO_WEB_ACCESS_LIMIT_BYTES,
        )
        .map(|reason| ResearchOperation::NoWebAccess { reason });
    }
    let title = required_string(object, operation, "title")?;
    let title = one_line(operation, "title", &title, RESEARCH_TITLE_LIMIT_BYTES)?;
    let body = long_text(object, operation, "body", RESEARCH_REPORT_LIMIT_BYTES)?;
    Ok(ResearchOperation::PublishReport { title, body })
}

fn is_web_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, rest)| {
        ["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) && !rest.is_empty()
    })
}

fn one_line(operation: &str, key: &str, value: &str, limit: usize) -> Result<String, String> {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if valid_text(&line, limit) {
        return Ok(line);
    }
    Err(size_problem(operation, key, line.len(), limit))
}

fn long_text(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
    limit: usize,
) -> Result<String, String> {
    let text: String = required_string(object, operation, key)?
        .trim()
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .collect();
    if !text.is_empty() && text.len() <= limit {
        return Ok(text);
    }
    Err(size_problem(operation, key, text.len(), limit))
}

fn size_problem(operation: &str, key: &str, size: usize, limit: usize) -> String {
    format!("{operation} key '{key}' must have 1 to {limit} bytes of text (got {size})")
}
