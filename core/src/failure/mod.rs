use std::error::Error;
use std::fmt::{Display, Formatter};
use std::time::SystemTime;

use acpc_protocol::orchestration::FailureKind;
use rust_i18n::t;
use serde_json::{Value, json};

use crate::strings::failure::{
    AGENT_HARNESS_LOST, AGENT_LIMIT_REACHED, AGENT_MODEL_UNAVAILABLE, AGENT_SIGN_IN_NEEDED,
    AGENT_START_REFUSED,
};

mod next_step;
mod read;

pub(crate) use next_step::{FailedAttempt, NextStep, OtherCandidate, next_step};
pub(crate) use read::{failure_in_answer, failure_in_notice};

const REASON_CHARACTERS: usize = 200;

#[derive(Debug, Clone)]
pub(crate) struct Failure {
    pub kind: FailureKind,
    pub retry_at: Option<SystemTime>,
    pub detail: String,
}

impl Failure {
    pub(crate) fn new(kind: FailureKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            retry_at: None,
            detail: detail.into(),
        }
    }

    pub(crate) fn error(kind: FailureKind, detail: impl Into<String>) -> anyhow::Error {
        Self::new(kind, detail).into()
    }

    pub(crate) fn sentence(&self, agent: &str) -> Option<String> {
        let sentence = sentence_about_the_agent(self.kind)?;
        Some(t!(sentence, agent = agent).into_owned())
    }

    pub(crate) fn log_details(&self) -> [(&'static str, Value); 3] {
        [
            ("kind", json!(self.kind)),
            ("affects", json!(self.kind.affects())),
            ("retry_at_ms", json!(self.retry_at_ms())),
        ]
    }

    pub(crate) fn retry_at_ms(&self) -> Option<u64> {
        self.retry_at.map(milliseconds)
    }

    pub(crate) fn reason(&self) -> String {
        first_line(&self.detail)
    }
}

impl Display for Failure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl Error for Failure {}

const fn sentence_about_the_agent(kind: FailureKind) -> Option<&'static str> {
    match kind {
        FailureKind::HarnessLost => Some(AGENT_HARNESS_LOST),
        FailureKind::StartRefused => Some(AGENT_START_REFUSED),
        FailureKind::SignInNeeded => Some(AGENT_SIGN_IN_NEEDED),
        FailureKind::ModelUnavailable => Some(AGENT_MODEL_UNAVAILABLE),
        FailureKind::LimitReached => Some(AGENT_LIMIT_REACHED),
        FailureKind::Cancelled
        | FailureKind::TimedOut
        | FailureKind::ContextFull
        | FailureKind::HistoryNotSaved
        | FailureKind::Failed => None,
    }
}

pub(crate) fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            since.as_millis().min(u128::from(u64::MAX)) as u64
        })
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or_default()
        .chars()
        .take(REASON_CHARACTERS)
        .collect()
}

pub(crate) fn kind_of(error: &anyhow::Error) -> Option<FailureKind> {
    known_failure(error).map(|failure| failure.kind)
}

pub(crate) fn failure_of(error: &anyhow::Error) -> Failure {
    let detail = format!("{error:#}");
    match known_failure(error) {
        Some(failure) => Failure {
            detail,
            ..failure.clone()
        },
        None => Failure::new(FailureKind::Failed, detail),
    }
}

pub(crate) fn with_detail(error: &anyhow::Error, detail: String) -> anyhow::Error {
    match known_failure(error) {
        Some(failure) => Failure {
            detail,
            ..failure.clone()
        }
        .into(),
        None => anyhow::anyhow!(detail),
    }
}

pub(crate) fn refused(error: &anyhow::Error, kind: FailureKind) -> anyhow::Error {
    let failure = failure_of(error);
    let unclear = matches!(failure.kind, FailureKind::Failed | FailureKind::TimedOut);
    Failure {
        kind: if unclear { kind } else { failure.kind },
        ..failure
    }
    .into()
}

fn known_failure(error: &anyhow::Error) -> Option<&Failure> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<Failure>())
}

pub fn login_required(error: &anyhow::Error) -> bool {
    kind_of(error) == Some(FailureKind::SignInNeeded)
}

pub fn history_write_failed(error: &anyhow::Error) -> bool {
    kind_of(error) == Some(FailureKind::HistoryNotSaved)
}

pub fn harness_was_lost(error: &anyhow::Error) -> bool {
    kind_of(error) == Some(FailureKind::HarnessLost)
}

pub fn harness_must_start_again(error: &anyhow::Error) -> bool {
    matches!(
        kind_of(error),
        Some(FailureKind::HarnessLost | FailureKind::TimedOut)
    )
}
