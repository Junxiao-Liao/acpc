use std::time::Duration;

use super::{DriverError, SubagentFailureClass, classify_driver_error};

const RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(30);
const LONGEST_RATE_LIMIT_COOLDOWN: Duration = Duration::from_mins(10);
const QUOTA_COOLDOWN: Duration = Duration::from_mins(10);
const UNKNOWN_MODEL_COOLDOWN: Duration = Duration::from_mins(30);
const LOGIN_COOLDOWN: Duration = Duration::from_mins(5);
const REASON_CHARACTERS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureScope {
    TaskOnly,
    CandidateModel,
    HarnessGlobal,
}

#[derive(Clone)]
pub(crate) struct AssignmentFailure {
    pub class: SubagentFailureClass,
    pub scope: FailureScope,
    pub cooldown: Option<Duration>,
    pub passes_by_itself: bool,
    pub reason: String,
}

impl AssignmentFailure {
    pub(crate) fn of_task(class: SubagentFailureClass, reason: &str) -> Self {
        Self {
            class,
            scope: FailureScope::TaskOnly,
            cooldown: None,
            passes_by_itself: false,
            reason: first_line(reason),
        }
    }

    fn of_candidate(cooldown: Duration, reason: &str) -> Self {
        Self {
            scope: FailureScope::CandidateModel,
            cooldown: Some(cooldown),
            ..Self::of_task(SubagentFailureClass::FatalError, reason)
        }
    }

    fn of_harness(class: SubagentFailureClass, cooldown: Option<Duration>, reason: &str) -> Self {
        Self {
            scope: FailureScope::HarnessGlobal,
            cooldown,
            ..Self::of_task(class, reason)
        }
    }

    fn of_rate_limit(retry_after: Option<Duration>, reason: &str) -> Self {
        Self {
            class: SubagentFailureClass::TransientCrash,
            passes_by_itself: true,
            ..Self::of_candidate(rate_limit_cooldown(retry_after), reason)
        }
    }
}

pub(crate) fn rate_limit_cooldown(retry_after: Option<Duration>) -> Duration {
    retry_after
        .unwrap_or(RATE_LIMIT_COOLDOWN)
        .min(LONGEST_RATE_LIMIT_COOLDOWN)
}

pub(crate) fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or_default()
        .chars()
        .take(REASON_CHARACTERS)
        .collect()
}

pub(crate) fn classify_subagent_error(error: &anyhow::Error) -> AssignmentFailure {
    let rendered = format!("{error:#}");
    if program_cannot_start(error) {
        return AssignmentFailure::of_task(SubagentFailureClass::FatalError, &rendered);
    }
    if ran_out_of_memory(&rendered.to_ascii_lowercase()) {
        return AssignmentFailure::of_task(SubagentFailureClass::Oom, &rendered);
    }
    let of_task = |class| AssignmentFailure::of_task(class, &rendered);
    match classify_driver_error(error) {
        Some(DriverError::RateLimited { retry_after, .. }) => {
            AssignmentFailure::of_rate_limit(*retry_after, &rendered)
        }
        Some(DriverError::QuotaOrCreditExhausted(_)) => {
            AssignmentFailure::of_candidate(QUOTA_COOLDOWN, &rendered)
        }
        Some(DriverError::ModelNotFound(_)) => {
            AssignmentFailure::of_candidate(UNKNOWN_MODEL_COOLDOWN, &rendered)
        }
        Some(DriverError::LoginRequired(_)) => AssignmentFailure::of_harness(
            SubagentFailureClass::FatalError,
            Some(LOGIN_COOLDOWN),
            &rendered,
        ),
        Some(DriverError::HarnessCrashed(_)) => {
            AssignmentFailure::of_harness(SubagentFailureClass::TransientCrash, None, &rendered)
        }
        Some(DriverError::HarnessDisconnected(_)) => of_task(SubagentFailureClass::TransportEof),
        Some(DriverError::TurnTimeout(_)) => of_task(SubagentFailureClass::Timeout),
        Some(DriverError::Cancelled(_)) => of_task(SubagentFailureClass::Cancelled),
        Some(
            DriverError::ContextLengthExceeded(_)
            | DriverError::ProtocolViolation(_)
            | DriverError::HistoryWriteFailed(_),
        ) => of_task(SubagentFailureClass::FatalError),
        Some(DriverError::Transient(_)) | None => of_task(SubagentFailureClass::TransientCrash),
    }
}

fn program_cannot_start(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            )
        })
    })
}

fn ran_out_of_memory(rendered: &str) -> bool {
    rendered.contains("out of memory")
        || rendered
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|part| part == "oom")
        || rendered.contains("memory allocation failed")
        || rendered.contains("cannot allocate memory")
}
