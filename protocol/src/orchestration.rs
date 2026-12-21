use serde::{Deserialize, Serialize};
use serde_json::Value;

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

pub const DISPATCH_PREFIX: &str = "ACPC_DISPATCH ";

#[derive(Debug, Clone, PartialEq)]
pub enum LeadOutput {
    Final,
    Dispatch(DispatchBatch),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchBatch {
    pub actions: Vec<DispatchAction>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum DispatchAction {
    Spawn {
        #[serde(alias = "worker")]
        label: Option<String>,
        task: String,
    },
    Await {
        handle: Option<String>,
        handles: Option<Vec<String>>,
        #[serde(default)]
        timeout_seconds: Option<u64>,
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

impl<'de> Deserialize<'de> for ReviewResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut value = Value::deserialize(deserializer)?;
        if let Some(object) = value.as_object_mut()
            && object.get("content") == Some(&Value::Null)
        {
            object.remove("content");
        }
        #[derive(Deserialize)]
        #[serde(tag = "decision", rename_all = "snake_case", deny_unknown_fields)]
        enum Strict {
            AllowOnce,
            Deny,
            Escalate,
            Answer { content: Value },
            Cancel,
        }
        match serde_json::from_value::<Strict>(value).map_err(serde::de::Error::custom)? {
            Strict::AllowOnce => Ok(Self::AllowOnce),
            Strict::Deny => Ok(Self::Deny),
            Strict::Escalate => Ok(Self::Escalate),
            Strict::Answer { content } => Ok(Self::Answer { content }),
            Strict::Cancel => Ok(Self::Cancel),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentLifecycle {
    Starting,
    Running,
    WaitingForReview,
    Closing,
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
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SubagentOperationOutput {
    Spawned {
        handle: String,
        label: String,
        state: AssignmentLifecycle,
    },
    ReviewResolved {
        ticket: String,
    },
    Cancelled {
        handle: String,
        label: String,
        already_requested: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AwaitResult {
    pub outcomes: Vec<SubagentOutcome>,
    pub reviews: Vec<SubagentReview>,
    pub pending: Vec<PendingHandle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<AwaitHandleError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingHandle {
    pub handle: String,
    pub label: String,
    pub state: AssignmentLifecycle,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AwaitHandleError {
    pub handle: String,
    pub message: String,
}

pub fn parse_directives(text: &str) -> anyhow::Result<LeadOutput> {
    let trimmed = text.trim();
    let Some(encoded) = trimmed.strip_prefix(DISPATCH_PREFIX) else {
        return Ok(LeadOutput::Final);
    };
    let batch: DispatchBatch = serde_json::from_str(encoded)
        .map_err(|_| anyhow::anyhow!("invalid orchestration directives"))?;
    validate_batch(&batch)?;
    Ok(LeadOutput::Dispatch(batch))
}

fn validate_batch(batch: &DispatchBatch) -> anyhow::Result<()> {
    use anyhow::ensure;
    ensure!(
        !batch.actions.is_empty() && batch.actions.len() <= 8,
        "invalid orchestration directives"
    );
    for action in &batch.actions {
        match action {
            DispatchAction::Spawn { label, task } => {
                if let Some(label) = label.as_deref().filter(|value| !value.trim().is_empty()) {
                    ensure!(valid_identifier(label), "invalid orchestration directives");
                }
                ensure!(
                    !task.trim().is_empty() && task.len() <= 16384,
                    "invalid orchestration directives"
                );
            }
            DispatchAction::Await {
                handle,
                handles,
                timeout_seconds,
            } => {
                let mut count = 0usize;
                if let Some(handle) = handle {
                    ensure!(valid_identifier(handle), "invalid orchestration directives");
                    count += 1;
                }
                if let Some(handles) = handles {
                    ensure!(!handles.is_empty(), "invalid orchestration directives");
                    for handle in handles {
                        ensure!(valid_identifier(handle), "invalid orchestration directives");
                        count += 1;
                    }
                }
                ensure!(count > 0, "invalid orchestration directives");
                if let Some(timeout) = timeout_seconds {
                    ensure!(
                        (1..=300).contains(timeout),
                        "invalid orchestration directives"
                    );
                }
            }
            DispatchAction::Cancel { handle } => {
                ensure!(valid_identifier(handle), "invalid orchestration directives");
            }
            DispatchAction::ResolveReview { ticket, response } => {
                ensure!(valid_identifier(ticket), "invalid orchestration directives");
                if let ReviewResponse::Answer { content } = response {
                    ensure!(
                        serde_json::to_vec(content).is_ok_and(|bytes| bytes.len() <= 4096),
                        "invalid orchestration directives"
                    );
                }
            }
        }
    }
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
}
