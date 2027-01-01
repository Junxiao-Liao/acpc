use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::board::{BoardOperation, parse_board_operation, validate_board_name};
use super::research::{ResearchOperation, parse_research_operation};
use super::tool_rights::ToolRights;
use crate::elicitation::{ANSWER_LIMIT_BYTES, answer_bytes};

pub const DELEGATION_TASK_LIMIT_BYTES: usize = 256 * 1024;
pub const DELEGATION_BATCH_LIMIT: usize = 64;
pub const DELEGATION_ACTION_LIMIT: usize = 64;
pub const DELEGATION_MAX_TIMEOUT_SECS: u64 = 86_400;
const CANDIDATE_NAME_LIMIT_BYTES: usize = 512;
const ASSIGNMENT_KEYS: [&str; 8] = [
    "label",
    "task",
    "candidate",
    "resume_handle",
    "timeout_secs",
    "allowed_tools",
    "denied_tools",
    "board",
];
const DELEGATE_KEYS: [&str; 2] = ["tasks", "board"];
const KEY_OF_OLDER_LEADS: &str = "native_resume";
const DELEGATION_SHAPE_ERROR: &str =
    "provide 'tasks' (non-empty array of assignments), with no other key than 'board' beside it";
const ASSIGNMENT_SHAPE_ERROR: &str = "each assignment requires 'task' and/or 'resume_handle'";
const FALLBACK_EXAMPLE: &str =
    "{\"action\":\"delegate\",\"tasks\":[{\"task\":\"inspect the parser\"}]}";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegatedTask {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub denied_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
}

impl DelegatedTask {
    pub fn tool_rights(&self) -> Result<ToolRights, String> {
        ToolRights::parse(self.allowed_tools.as_deref(), self.denied_tools.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DelegationOperation {
    Delegate {
        tasks: Vec<DelegatedTask>,
    },
    Message {
        handle: String,
        message: String,
    },
    ResolveReview {
        ticket: String,
        response: ReviewResponse,
    },
    Cancel {
        handle: String,
    },
    Research(ResearchOperation),
    Board(BoardOperation),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ReviewResponse {
    AllowOnce,
    Deny,
    Escalate,
    Answer { content: Value },
    Cancel,
}

pub fn parse_delegation_operation(
    operation: &str,
    arguments: &Value,
) -> Result<DelegationOperation, String> {
    if let Some(research) = parse_research_operation(operation, arguments) {
        return research.map(DelegationOperation::Research);
    }
    if let Some(board) = parse_board_operation(operation, arguments) {
        return board.map(DelegationOperation::Board);
    }
    match operation {
        "delegate" => parse_delegate(operation, arguments),
        "message_subagent" | "message" => parse_message(operation, arguments),
        "resolve_subagent_review" | "resolve_review" => parse_review(operation, arguments),
        "cancel_subagent" | "cancel" => parse_cancel(operation, arguments),
        _ => Err(format!(
            "unknown delegation operation '{}'; use delegate, message, resolve_review, or cancel",
            bounded_operation(operation)
        )),
    }
}

pub fn parse_fallback_operations(payload: &str) -> Result<Vec<DelegationOperation>, String> {
    let value = serde_json::from_str::<Value>(payload)
        .map_err(|_| format!("malformed JSON; expected {FALLBACK_EXAMPLE}"))?;
    let object = value.as_object().ok_or_else(|| {
        format!("delegation payload must be a JSON object like {FALLBACK_EXAMPLE}")
    })?;
    if let Some(actions) = object.get("actions") {
        reject_unknown_keys(object, &["actions"], "acpc-delegate")?;
        let items = actions.as_array().ok_or_else(|| {
            "actions must be a non-empty array of delegation action objects".to_owned()
        })?;
        if items.is_empty() || items.len() > DELEGATION_ACTION_LIMIT {
            return Err(format!(
                "actions must be a non-empty array of at most {DELEGATION_ACTION_LIMIT} delegation actions"
            ));
        }
        return items
            .iter()
            .map(parse_fallback_operation)
            .collect::<Result<Vec<_>, _>>();
    }
    parse_fallback_operation(&value).map(|operation| vec![operation])
}

fn parse_fallback_operation(value: &Value) -> Result<DelegationOperation, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "each delegation action must be a JSON object".to_owned())?;
    let action = match object.get("action") {
        Some(Value::String(action)) if !action.trim().is_empty() => action.clone(),
        _ => {
            return Err(
                "missing required string key 'action'; use delegate, message, resolve_review, or cancel"
                    .to_owned(),
            );
        }
    };
    if !matches!(
        action.as_str(),
        "delegate"
            | "message"
            | "resolve_review"
            | "cancel"
            | "set_plan"
            | "save_passage"
            | "post"
            | "read_board"
    ) {
        return Err(format!(
            "unknown action '{}'; use delegate, message, resolve_review, or cancel",
            bounded_operation(&action)
        ));
    }
    let mut arguments = object.clone();
    arguments.remove("action");
    parse_delegation_operation(&action, &Value::Object(arguments))
}

fn parse_delegate(operation: &str, value: &Value) -> Result<DelegationOperation, String> {
    let object = &without_key_of_older_leads(operation_object(operation, value)?);
    let legacy: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !DELEGATE_KEYS.contains(key) && ASSIGNMENT_KEYS.contains(key))
        .collect();
    if !legacy.is_empty() {
        return Err(format!(
            "{operation} takes 'tasks' (array) and optional 'board'; move {} into 'tasks[]'",
            legacy.join(", ")
        ));
    }
    reject_unknown_keys(object, &DELEGATE_KEYS, operation)?;
    let board = optional_string(object, operation, "board")?;
    validate_board_name(board.as_deref())?;
    let Some(tasks) = object.get("tasks") else {
        return Err(format!("{operation} is missing required key 'tasks'"));
    };
    let tasks = on_board(parse_batch(tasks, operation)?, board.as_deref());
    Ok(DelegationOperation::Delegate { tasks })
}

fn on_board(tasks: Vec<DelegatedTask>, board: Option<&str>) -> Vec<DelegatedTask> {
    tasks
        .into_iter()
        .map(|task| DelegatedTask {
            board: task.board.or_else(|| board.map(str::to_owned)),
            ..task
        })
        .collect()
}

fn without_key_of_older_leads(object: &Map<String, Value>) -> Map<String, Value> {
    object
        .iter()
        .filter(|(key, _)| *key != KEY_OF_OLDER_LEADS)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn parse_batch(tasks: &Value, operation: &str) -> Result<Vec<DelegatedTask>, String> {
    let items = tasks
        .as_array()
        .ok_or_else(|| format!("{operation} key 'tasks' must be a non-empty array"))?;
    if items.is_empty() {
        return Err(DELEGATION_SHAPE_ERROR.to_owned());
    }
    if items.len() > DELEGATION_BATCH_LIMIT {
        return Err(format!(
            "tasks array must contain at most {DELEGATION_BATCH_LIMIT} assignments (got {}); split into smaller batches",
            items.len()
        ));
    }
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let object = item
                .as_object()
                .ok_or_else(|| format!("{operation} key 'tasks[{index}]' must be an object"))?;
            let object = &without_key_of_older_leads(object);
            reject_unknown_keys(object, &ASSIGNMENT_KEYS, operation)?;
            parse_assignment(object, operation)
        })
        .collect()
}

fn parse_assignment(object: &Map<String, Value>, operation: &str) -> Result<DelegatedTask, String> {
    let resume_handle = optional_string(object, operation, "resume_handle")?;
    let assignment = DelegatedTask {
        label: optional_string(object, operation, "label")?,
        task: optional_string(object, operation, "task")?,
        candidate: optional_string(object, operation, "candidate")?,
        resume_handle,
        timeout_secs: optional_u64(object, operation, "timeout_secs")?,
        allowed_tools: optional_strings(object, operation, "allowed_tools")?,
        denied_tools: optional_strings(object, operation, "denied_tools")?,
        board: optional_string(object, operation, "board")?,
    };
    validate_delegated_task(&assignment)?;
    Ok(assignment)
}

fn parse_review(operation: &str, value: &Value) -> Result<DelegationOperation, String> {
    let object = operation_object(operation, value)?;
    reject_unknown_keys(object, &["ticket", "response"], operation)?;
    let ticket = required_string(object, operation, "ticket")?;
    if !valid_identifier(&ticket) {
        return Err("ticket must be non-empty text without control characters".to_owned());
    }
    let Some(encoded) = object.get("response").filter(|value| !value.is_null()) else {
        return Err(format!("{operation} is missing required key 'response'"));
    };
    let response = parse_review_response(encoded)?;
    Ok(DelegationOperation::ResolveReview { ticket, response })
}

fn parse_review_response(encoded: &Value) -> Result<ReviewResponse, String> {
    const SHAPE: &str = "review response must be an object with 'decision' one of allow_once, deny, escalate, answer, cancel; 'content' is only allowed for answer";
    let object = encoded.as_object().ok_or_else(|| SHAPE.to_owned())?;
    if object
        .keys()
        .any(|key| key != "decision" && key != "content")
    {
        return Err(SHAPE.to_owned());
    }
    let decision = object
        .get("decision")
        .and_then(Value::as_str)
        .ok_or_else(|| SHAPE.to_owned())?;
    if decision != "answer" && object.contains_key("content") {
        return Err(SHAPE.to_owned());
    }
    let response = match decision {
        "allow_once" => ReviewResponse::AllowOnce,
        "deny" => ReviewResponse::Deny,
        "escalate" => ReviewResponse::Escalate,
        "cancel" => ReviewResponse::Cancel,
        "answer" => {
            let content = object
                .get("content")
                .and_then(Value::as_object)
                .ok_or_else(|| "answer content must be a JSON object".to_owned())?;
            let size = answer_bytes(content);
            if size > ANSWER_LIMIT_BYTES {
                return Err(format!(
                    "answer content is {size} bytes long; {ANSWER_LIMIT_BYTES} bytes is the most"
                ));
            }
            ReviewResponse::Answer {
                content: Value::Object(content.clone()),
            }
        }
        _ => return Err(SHAPE.to_owned()),
    };
    Ok(response)
}

fn parse_cancel(operation: &str, value: &Value) -> Result<DelegationOperation, String> {
    let object = operation_object(operation, value)?;
    reject_unknown_keys(object, &["handle"], operation)?;
    let handle = required_string(object, operation, "handle")?;
    if !valid_identifier(&handle) {
        return Err("handle must be non-empty text without control characters".to_owned());
    }
    Ok(DelegationOperation::Cancel { handle })
}

fn parse_message(operation: &str, value: &Value) -> Result<DelegationOperation, String> {
    let object = operation_object(operation, value)?;
    reject_unknown_keys(object, &["handle", "message"], operation)?;
    let handle = required_string(object, operation, "handle")?;
    if !valid_identifier(&handle) {
        return Err("handle must be non-empty text without control characters".to_owned());
    }
    let message = required_string(object, operation, "message")?;
    validate_task_text(&message)?;
    Ok(DelegationOperation::Message { handle, message })
}

fn validate_delegated_task(item: &DelegatedTask) -> Result<(), String> {
    validate_label(item.label.as_deref())?;
    validate_board_name(item.board.as_deref())?;
    if let Some(task) = item.task.as_deref() {
        validate_task_text(task)?;
    }
    if let Some(candidate) = item.candidate.as_deref()
        && !valid_text(candidate, CANDIDATE_NAME_LIMIT_BYTES)
    {
        return Err(format!(
            "candidate must be non-empty text of at most {CANDIDATE_NAME_LIMIT_BYTES} bytes without control characters"
        ));
    }
    if item.task.is_none() && item.resume_handle.is_none() {
        return Err(ASSIGNMENT_SHAPE_ERROR.to_owned());
    }
    if let Some(handle) = item.resume_handle.as_deref()
        && !valid_identifier(handle)
    {
        return Err("resume_handle must be non-empty text without control characters".to_owned());
    }
    if let Some(timeout) = item.timeout_secs
        && timeout > DELEGATION_MAX_TIMEOUT_SECS
    {
        return Err(format!(
            "timeout_secs must be at most {DELEGATION_MAX_TIMEOUT_SECS}; 0 means no limit"
        ));
    }
    item.tool_rights().map(|_| ())
}

fn validate_task_text(task: &str) -> Result<(), String> {
    if task.trim().is_empty() {
        return Err("task must be a non-empty string".to_owned());
    }
    if task.len() > DELEGATION_TASK_LIMIT_BYTES {
        return Err(format!(
            "task exceeds {}-byte limit (got {} bytes); split into smaller assignments or pass file paths instead of pasting file contents",
            DELEGATION_TASK_LIMIT_BYTES,
            task.len()
        ));
    }
    Ok(())
}

fn validate_label(label: Option<&str>) -> Result<(), String> {
    let Some(label) = label else {
        return Ok(());
    };
    if label.trim().is_empty() {
        return Err("label must be a non-empty string when supplied".to_owned());
    }
    if label.len() > 32 {
        return Err("label exceeds the 32 byte limit".to_owned());
    }
    if label.chars().any(char::is_control) {
        return Err("label must not contain control characters".to_owned());
    }
    Ok(())
}

pub(super) fn operation_object<'a>(
    operation: &str,
    value: &'a Value,
) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{operation} arguments must be an object"))
}

pub(super) fn reject_unknown_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    operation: &str,
) -> Result<(), String> {
    let unexpected = object
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if unexpected.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{operation} unknown argument(s): {}; allowed arguments are: {}",
        unexpected.join(", "),
        allowed.join(", ")
    ))
}

fn optional_string(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<Option<String>, String> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("{operation} key '{key}' must be a string")),
    }
}

pub(super) fn optional_u64(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<Option<u64>, String> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Number(value)) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{operation} key '{key}' must be a positive integer")),
        Some(_) => Err(format!(
            "{operation} key '{key}' must be a positive integer"
        )),
    }
}

pub(super) fn optional_strings(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<Option<Vec<String>>, String> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    value
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
        .map(Some)
        .ok_or_else(|| format!("{operation} key '{key}' must be an array of strings"))
}

pub(super) fn required_string(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<String, String> {
    match optional_string(object, operation, key)? {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(format!("{operation} is missing required key '{key}'")),
    }
}

fn valid_identifier(value: &str) -> bool {
    valid_text(value, 128)
}

pub(super) fn valid_text(value: &str, limit_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit_bytes && !value.chars().any(char::is_control)
}

fn bounded_operation(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(80)
        .collect()
}
