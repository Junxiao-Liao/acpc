use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentLifecycle {
    Queued,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<String>,
    pub state: AssignmentLifecycle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentOutcome {
    pub handle: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<String>,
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

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}
