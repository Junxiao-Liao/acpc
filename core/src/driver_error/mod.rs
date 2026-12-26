use std::error::Error;
use std::fmt::{Display, Formatter};
use std::time::Duration;

mod classify;

pub(crate) use classify::{classify_rpc_error, classify_stop_or_notice};

#[derive(Debug, Clone)]
pub(crate) enum DriverError {
    HarnessDisconnected(String),
    HarnessCrashed(String),
    HistoryWriteFailed(String),
    ProtocolViolation(String),
    Cancelled(String),
    TurnTimeout(String),
    LoginRequired(String),
    RateLimited {
        retry_after: Option<Duration>,
        detail: String,
    },
    QuotaOrCreditExhausted(String),
    ContextLengthExceeded(String),
    ModelNotFound(String),
    Transient(String),
}

impl DriverError {
    pub(crate) fn harness_disconnected(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::HarnessDisconnected(message.into()))
    }

    pub(crate) fn harness_crashed(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::HarnessCrashed(message.into()))
    }

    pub(crate) fn history_write_failed(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::HistoryWriteFailed(message.into()))
    }

    pub(crate) fn protocol_violation(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::ProtocolViolation(message.into()))
    }

    pub(crate) fn cancelled(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::Cancelled(message.into()))
    }

    pub(crate) fn turn_timeout(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::TurnTimeout(message.into()))
    }

    pub(crate) fn transient(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self::Transient(message.into()))
    }

    fn fatal(&self) -> bool {
        matches!(
            self,
            Self::HarnessDisconnected(_)
                | Self::HarnessCrashed(_)
                | Self::HistoryWriteFailed(_)
                | Self::ProtocolViolation(_)
                | Self::TurnTimeout(_)
        )
    }

    fn with_message(&self, message: String) -> Self {
        match self {
            Self::HarnessDisconnected(_) => Self::HarnessDisconnected(message),
            Self::HarnessCrashed(_) => Self::HarnessCrashed(message),
            Self::HistoryWriteFailed(_) => Self::HistoryWriteFailed(message),
            Self::ProtocolViolation(_) => Self::ProtocolViolation(message),
            Self::Cancelled(_) => Self::Cancelled(message),
            Self::TurnTimeout(_) => Self::TurnTimeout(message),
            Self::LoginRequired(_) => Self::LoginRequired(message),
            Self::RateLimited { retry_after, .. } => Self::RateLimited {
                retry_after: *retry_after,
                detail: message,
            },
            Self::QuotaOrCreditExhausted(_) => Self::QuotaOrCreditExhausted(message),
            Self::ContextLengthExceeded(_) => Self::ContextLengthExceeded(message),
            Self::ModelNotFound(_) => Self::ModelNotFound(message),
            Self::Transient(_) => Self::Transient(message),
        }
    }
}

impl Display for DriverError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HarnessDisconnected(message)
            | Self::HarnessCrashed(message)
            | Self::HistoryWriteFailed(message)
            | Self::ProtocolViolation(message)
            | Self::Cancelled(message)
            | Self::TurnTimeout(message)
            | Self::LoginRequired(message)
            | Self::RateLimited {
                detail: message, ..
            }
            | Self::QuotaOrCreditExhausted(message)
            | Self::ContextLengthExceeded(message)
            | Self::ModelNotFound(message)
            | Self::Transient(message) => formatter.write_str(message),
        }
    }
}

impl Error for DriverError {}

pub(crate) fn classify_driver_error(error: &anyhow::Error) -> Option<&DriverError> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<DriverError>())
}

pub fn login_required(error: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(error),
        Some(DriverError::LoginRequired(_))
    )
}

pub fn history_write_failed(error: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(error),
        Some(DriverError::HistoryWriteFailed(_))
    )
}

pub fn harness_must_start_again(error: &anyhow::Error) -> bool {
    is_fatal_driver_error(error) && !history_write_failed(error)
}

pub(crate) fn is_fatal_driver_error(error: &anyhow::Error) -> bool {
    classify_driver_error(error).is_some_and(DriverError::fatal)
}

pub(crate) fn enrich_driver_error(error: &anyhow::Error, message: String) -> Option<anyhow::Error> {
    classify_driver_error(error).map(|driver| anyhow::Error::new(driver.with_message(message)))
}
