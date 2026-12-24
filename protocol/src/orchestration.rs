use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Lead,
    Middle,
    Worker,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Middle => "middle",
            Self::Worker => "worker",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lead => "Lead",
            Self::Middle => "Middle",
            Self::Worker => "Worker",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "lead" => Some(Self::Lead),
            "middle" | "coordinator" => Some(Self::Middle),
            "worker" => Some(Self::Worker),
            _ => None,
        }
    }
}

pub const DELEGATION_TASK_LIMIT_BYTES: usize = 16 * 1024;
pub const DELEGATION_BATCH_LIMIT: usize = 8;
pub const DELEGATION_ACTION_LIMIT: usize = 8;
pub const DELEGATION_MAX_TIMEOUT_SECS: u64 = 86_400;
const DELEGATION_SHAPE_ERROR: &str =
    "provide 'task' and/or 'resume_handle' for one assignment, or 'tasks' (non-empty array), without mixing single-assignment keys into a batch";
const FALLBACK_EXAMPLE: &str = "{\"action\":\"delegate\",\"task\":\"inspect the parser\"}";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegatedTask {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub native_resume: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DelegationOperation {
    Delegate {
        tasks: Vec<DelegatedTask>,
    },
    ResolveReview {
        ticket: String,
        response: ReviewResponse,
    },
    Cancel {
        handle: String,
    },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentLifecycle {
    Starting,
    Running,
    WaitingForReview,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentOutcomeStatus {
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentFailureClass {
    TransientCrash,
    Oom,
    TransportEof,
    Timeout,
    Cancelled,
    FatalError,
}

impl SubagentFailureClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TransientCrash => "transient_crash",
            Self::Oom => "oom",
            Self::TransportEof => "transport_eof",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::FatalError => "fatal_error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "transient_crash" => Some(Self::TransientCrash),
            "oom" => Some(Self::Oom),
            "transport_eof" => Some(Self::TransportEof),
            "timeout" => Some(Self::Timeout),
            "cancelled" => Some(Self::Cancelled),
            "fatal_error" => Some(Self::FatalError),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentDescriptor {
    pub handle: String,
    pub label: String,
    pub state: AssignmentLifecycle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentOutcome {
    pub handle: String,
    pub label: String,
    pub status: AssignmentOutcomeStatus,
    pub report: String,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_class: Option<SubagentFailureClass>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub resumable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_instruction: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentReviewKind {
    Permission,
    Question,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentReview {
    pub ticket: String,
    pub handle: String,
    pub label: String,
    pub kind: SubagentReviewKind,
    pub actor: String,
    pub title: String,
    pub detail: String,
    pub revision: u64,
    pub allowed_decisions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_schema: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegateOutput {
    pub delegated: Vec<SubagentDescriptor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewResolutionStatus {
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewResolutionOutput {
    pub ticket: String,
    pub status: ReviewResolutionStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelSubagentStatus {
    Cancelled,
    AlreadyFinished,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelSubagentOutput {
    pub handle: String,
    pub label: String,
    pub status: CancelSubagentStatus,
    pub already_finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_state: Option<AssignmentLifecycle>,
}

pub fn parse_delegation_operation(
    operation: &str,
    arguments: &Value,
) -> Result<DelegationOperation, String> {
    match operation {
        "delegate" => parse_delegate(operation, arguments),
        "resolve_subagent_review" | "resolve_review" => parse_review(operation, arguments),
        "cancel_subagent" | "cancel" => parse_cancel(operation, arguments),
        _ => Err(format!(
            "unknown delegation operation '{}'; use delegate, resolve_review, or cancel",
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
                "missing required string key 'action'; use delegate, resolve_review, or cancel"
                    .to_owned(),
            );
        }
    };
    if !matches!(action.as_str(), "delegate" | "resolve_review" | "cancel") {
        return Err(format!(
            "unknown action '{}'; use delegate, resolve_review, or cancel",
            bounded_operation(&action)
        ));
    }
    let mut arguments = object.clone();
    arguments.remove("action");
    parse_delegation_operation(&action, &Value::Object(arguments))
}

fn parse_delegate(operation: &str, value: &Value) -> Result<DelegationOperation, String> {
    let object = operation_object(operation, value)?;
    reject_unknown_keys(
        object,
        &[
            "label",
            "task",
            "tasks",
            "resume_handle",
            "timeout_secs",
            "native_resume",
        ],
        operation,
    )?;
    let label = optional_string(object, operation, "label")?;
    let task = optional_string(object, operation, "task")?;
    let resume_handle = optional_string(object, operation, "resume_handle")?;
    let timeout_secs = optional_u64(object, operation, "timeout_secs")?;
    let native_resume_value = optional_bool(object, operation, "native_resume")?;
    let tasks = optional_task_array(object, operation)?;
    if tasks.is_some() && native_resume_value.is_some() {
        return Err("single-assignment keys are only valid without 'tasks'".to_owned());
    }
    let native_resume = native_resume_value.unwrap_or(false);
    delegated_tasks(
        label,
        task,
        resume_handle,
        timeout_secs,
        native_resume,
        tasks,
    )
    .map(|tasks| DelegationOperation::Delegate { tasks })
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
                .filter(|content| content.is_object())
                .cloned()
                .ok_or_else(|| "answer content must be a JSON object".to_owned())?;
            let size = serde_json::to_vec(&content)
                .map(|bytes| bytes.len())
                .unwrap_or(usize::MAX);
            if size > 4096 {
                return Err("answer content exceeds the 4096 byte limit".to_owned());
            }
            ReviewResponse::Answer { content }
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

fn delegated_tasks(
    label: Option<String>,
    task: Option<String>,
    resume_handle: Option<String>,
    timeout_secs: Option<u64>,
    native_resume: bool,
    tasks: Option<Vec<DelegatedTask>>,
) -> Result<Vec<DelegatedTask>, String> {
    match tasks {
        Some(tasks) => {
            if label.is_some()
                || task.is_some()
                || resume_handle.is_some()
                || timeout_secs.is_some()
                || native_resume
            {
                return Err(
                    "single-assignment keys are only valid without 'tasks'".to_owned()
                );
            }
            if tasks.is_empty() {
                return Err(DELEGATION_SHAPE_ERROR.to_owned());
            }
            if tasks.len() > DELEGATION_BATCH_LIMIT {
                return Err(format!(
                    "tasks array must contain at most {DELEGATION_BATCH_LIMIT} assignments (got {}); split into smaller batches",
                    tasks.len()
                ));
            }
            for item in &tasks {
                validate_delegated_task(item)?;
            }
            Ok(tasks)
        }
        None => {
            let item = DelegatedTask {
                label,
                task,
                resume_handle,
                timeout_secs,
                native_resume,
            };
            validate_delegated_task(&item)?;
            Ok(vec![item])
        }
    }
}

fn validate_delegated_task(item: &DelegatedTask) -> Result<(), String> {
    validate_label(item.label.as_deref())?;
    if let Some(task) = item.task.as_deref() {
        validate_task_text(task)?;
    }
    if item.task.is_none() && item.resume_handle.is_none() {
        return Err(DELEGATION_SHAPE_ERROR.to_owned());
    }
    if let Some(handle) = item.resume_handle.as_deref()
        && !valid_identifier(handle)
    {
        return Err("resume_handle must be non-empty text without control characters".to_owned());
    }
    if item.native_resume && item.resume_handle.is_none() {
        return Err("native_resume is only valid with resume_handle".to_owned());
    }
    if let Some(timeout) = item.timeout_secs
        && (timeout == 0 || timeout > DELEGATION_MAX_TIMEOUT_SECS)
    {
        return Err(format!(
            "timeout_secs must be between 1 and {DELEGATION_MAX_TIMEOUT_SECS}"
        ));
    }
    Ok(())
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

fn operation_object<'a>(
    operation: &str,
    value: &'a Value,
) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{operation} arguments must be an object"))
}

fn reject_unknown_keys(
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

fn optional_u64(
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
        Some(_) => Err(format!("{operation} key '{key}' must be a positive integer")),
    }
}

fn optional_bool(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<Option<bool>, String> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{operation} key '{key}' must be a boolean")),
    }
}

fn required_string(
    object: &Map<String, Value>,
    operation: &str,
    key: &str,
) -> Result<String, String> {
    match optional_string(object, operation, key)? {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(format!("{operation} is missing required key '{key}'")),
    }
}

fn optional_task_array(
    object: &Map<String, Value>,
    operation: &str,
) -> Result<Option<Vec<DelegatedTask>>, String> {
    let Some(value) = object.get("tasks") else {
        return Ok(None);
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("{operation} key 'tasks' must be a non-empty array"))?;
    let mut tasks = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let item_object = item
            .as_object()
            .ok_or_else(|| format!("{operation} key 'tasks[{index}]' must be an object"))?;
        reject_unknown_keys(
            item_object,
            &["label", "task", "resume_handle", "timeout_secs", "native_resume"],
            operation,
        )?;
        let label = optional_string(item_object, operation, "label")?;
        let task = optional_string(item_object, operation, "task")?;
        let resume_handle = optional_string(item_object, operation, "resume_handle")?;
        let timeout_secs = optional_u64(item_object, operation, "timeout_secs")?;
        let native_resume =
            optional_bool(item_object, operation, "native_resume")?.unwrap_or(false);
        tasks.push(DelegatedTask {
            label,
            task,
            resume_handle,
            timeout_secs,
            native_resume,
        });
    }
    Ok(Some(tasks))
}

fn valid_identifier(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
}

fn bounded_operation(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(80)
        .collect()
}

fn is_false(value: &bool) -> bool {
    !*value
}
