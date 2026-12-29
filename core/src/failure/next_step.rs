use std::time::{Duration, SystemTime};

use acpc_protocol::orchestration::{Affected, FailureKind};

pub(crate) enum NextStep<Candidate> {
    Wait,
    MoveTo(Candidate),
    Report,
}

pub(crate) struct FailedAttempt {
    pub kind: FailureKind,
    pub free_again: SystemTime,
    pub worked_for: Duration,
    pub may_try_again: bool,
    pub longest_wait: Option<Duration>,
}

pub(crate) struct OtherCandidate<Candidate> {
    pub candidate: Candidate,
    pub rests_until: Option<SystemTime>,
    pub distance_in_intelligence: u8,
}

pub(crate) fn next_step<Candidate>(
    attempt: &FailedAttempt,
    others: impl IntoIterator<Item = OtherCandidate<Candidate>>,
    now: SystemTime,
) -> NextStep<Candidate> {
    let passes = attempt.kind.passes_by_itself();
    if attempt.kind.affects() == Affected::Task && !passes {
        return NextStep::Report;
    }
    let wait_until = |until: SystemTime| until.duration_since(now).unwrap_or_default();
    let is_acceptable = |wait: Duration| attempt.longest_wait.is_none_or(|longest| wait <= longest);
    let own_wait = Some(wait_until(attempt.free_again))
        .filter(|wait| passes && attempt.may_try_again && is_acceptable(*wait));
    if own_wait.is_some_and(|wait| wait <= attempt.worked_for) {
        return NextStep::Wait;
    }
    let best = others
        .into_iter()
        .map(|other| (other.rests_until.map_or(Duration::ZERO, wait_until), other))
        .filter(|(wait, _)| is_acceptable(*wait) && own_wait.is_none_or(|own| *wait < own))
        .min_by_key(|(wait, other)| (*wait, other.distance_in_intelligence));
    match (best, own_wait) {
        (Some((_, other)), _) => NextStep::MoveTo(other.candidate),
        (None, Some(_)) => NextStep::Wait,
        (None, None) => NextStep::Report,
    }
}
