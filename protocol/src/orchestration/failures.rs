use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Cancelled,
    TimedOut,
    ContextFull,
    HistoryNotSaved,
    HarnessLost,
    StartRefused,
    SignInNeeded,
    ModelUnavailable,
    LimitReached,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Affected {
    Task,
    Model,
    Harness,
}

impl FailureKind {
    const ALL: [Self; 10] = [
        Self::Cancelled,
        Self::TimedOut,
        Self::ContextFull,
        Self::HistoryNotSaved,
        Self::HarnessLost,
        Self::StartRefused,
        Self::SignInNeeded,
        Self::ModelUnavailable,
        Self::LimitReached,
        Self::Failed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
            Self::ContextFull => "context_full",
            Self::HistoryNotSaved => "history_not_saved",
            Self::HarnessLost => "harness_lost",
            Self::StartRefused => "start_refused",
            Self::SignInNeeded => "sign_in_needed",
            Self::ModelUnavailable => "model_unavailable",
            Self::LimitReached => "limit_reached",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    pub fn affects(self) -> Affected {
        match self {
            Self::LimitReached | Self::ModelUnavailable => Affected::Model,
            Self::SignInNeeded | Self::StartRefused => Affected::Harness,
            Self::Cancelled
            | Self::TimedOut
            | Self::ContextFull
            | Self::HistoryNotSaved
            | Self::HarnessLost
            | Self::Failed => Affected::Task,
        }
    }

    pub fn passes_by_itself(self) -> bool {
        matches!(self, Self::LimitReached | Self::HarnessLost)
    }

    pub fn keeps_session(self) -> bool {
        !matches!(self, Self::HarnessLost | Self::ContextFull | Self::Failed)
    }
}
