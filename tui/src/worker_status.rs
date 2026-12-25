use std::borrow::Cow;

use rust_i18n::t;
use serde_json::Value;

use crate::strings::app;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkerStatus {
    Running,
    Queued,
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl WorkerStatus {
    pub(crate) fn from_state(state: &str, stop_reason: Option<&str>) -> Self {
        if state == "running" {
            return Self::Running;
        }
        if state == "queued" {
            return Self::Queued;
        }
        match stop_reason {
            _ if matches!(state, "waiting" | "pending") => Self::Waiting,
            Some("cancelled") => Self::Cancelled,
            Some("end_turn") | Some("completed") | Some("done") => Self::Done,
            Some(_) => Self::Failed,
            None if state == "idle" => Self::Done,
            None => Self::Waiting,
        }
    }

    pub(crate) fn label(self) -> Cow<'static, str> {
        match self {
            Self::Running => t!(app::WORKER_STATUS_RUNNING),
            Self::Queued => t!(app::WORKER_STATUS_QUEUED),
            Self::Waiting => t!(app::WORKER_STATUS_WAITING),
            Self::Done => t!(app::WORKER_STATUS_DONE),
            Self::Failed => t!(app::WORKER_STATUS_FAILED),
            Self::Cancelled => t!(app::WORKER_STATUS_CANCELLED),
        }
    }

    pub(crate) fn glyph(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Queued | Self::Waiting => "◌",
            Self::Done => "✓",
            Self::Failed => "×",
            Self::Cancelled => "⊘",
        }
    }

    pub(crate) fn unusual_stop(self, stop_reason: Option<&str>) -> Option<&str> {
        stop_reason.filter(|reason| self == Self::Failed && *reason != "error")
    }

    pub(crate) fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

pub(crate) fn awaited_slot(state: &Value) -> Option<String> {
    let limit = state.get("limit")?;
    let harness = limit.get("harnessId").and_then(Value::as_str)?;
    let max = limit.get("maxConcurrent").and_then(Value::as_u64)?;
    let agents = match limit.get("modelId").and_then(Value::as_str) {
        Some(model) => format!("{harness}/{model}"),
        None => harness.to_owned(),
    };
    Some(t!(app::WORKER_AWAITS_SLOT, agents = agents, max = max).into_owned())
}
