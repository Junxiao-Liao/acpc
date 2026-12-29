use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use acpc_protocol::orchestration::{Affected, FailureKind};

use super::CountedAgent;
use crate::failure::Failure;

const FIRST_REST: Duration = Duration::from_secs(30);
const LONGEST_UNSTATED_REST: Duration = Duration::from_mins(10);
const CRASHES_WITHOUT_A_REST: u32 = 2;
const MOST_DOUBLINGS: u32 = 5;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum RestingTarget {
    Harness(String),
    Candidate(CountedAgent),
}

#[derive(Clone)]
pub(crate) struct Rest {
    pub until: SystemTime,
    pub failure: Failure,
    began: SystemTime,
    failures_in_a_row: u32,
}

impl Rest {
    pub(crate) fn seconds_left(&self) -> u64 {
        self.left().as_secs().max(1)
    }

    pub(crate) fn left(&self) -> Duration {
        self.until
            .duration_since(SystemTime::now())
            .unwrap_or_default()
    }

    pub(crate) fn passes_by_itself(&self) -> bool {
        self.failure.kind.passes_by_itself()
    }
}

#[derive(Default)]
pub(super) struct CandidateHealth {
    rests: BTreeMap<RestingTarget, Rest>,
}

impl CandidateHealth {
    pub(super) fn rest_of(&self, agent: &CountedAgent) -> Option<Rest> {
        let now = SystemTime::now();
        targets_of(agent)
            .iter()
            .filter_map(|target| self.rests.get(target))
            .filter(|rest| rest.until > now)
            .max_by_key(|rest| rest.until)
            .cloned()
    }

    pub(super) fn record_success(&mut self, agent: &CountedAgent, started: SystemTime) {
        let targets = targets_of(agent);
        self.rests.retain(|target, rest| {
            let guessed = rest.passes_by_itself() && rest.failure.retry_at.is_none();
            !(targets.contains(target) && (guessed || rest.began <= started))
        });
    }

    pub(super) fn record_failure(&mut self, agent: CountedAgent, failure: Failure) {
        let target = match (failure.kind, failure.kind.affects()) {
            (FailureKind::HarnessLost, _) | (_, Affected::Harness) => {
                RestingTarget::Harness(agent.harness_id)
            }
            (_, Affected::Model) => RestingTarget::Candidate(agent),
            (_, Affected::Task) => return,
        };
        let now = SystemTime::now();
        let known = self.rests.get(&target);
        let failures_in_a_row = match known {
            Some(rest) if rest.until > now => rest.failures_in_a_row,
            Some(rest) => rest.failures_in_a_row + 1,
            None => 1,
        };
        let forgiven = if failure.kind == FailureKind::HarnessLost {
            CRASHES_WITHOUT_A_REST
        } else {
            0
        };
        let until = failure
            .retry_at
            .unwrap_or_else(|| now + rest_after(failures_in_a_row.saturating_sub(forgiven)));
        if known.is_none_or(|rest| rest.until <= until) {
            self.rests.insert(
                target,
                Rest {
                    until,
                    failure,
                    began: now,
                    failures_in_a_row,
                },
            );
        }
    }
}

fn targets_of(agent: &CountedAgent) -> [RestingTarget; 2] {
    [
        RestingTarget::Harness(agent.harness_id.clone()),
        RestingTarget::Candidate(agent.clone()),
    ]
}

fn rest_after(failures: u32) -> Duration {
    let Some(doublings) = failures.checked_sub(1) else {
        return Duration::ZERO;
    };
    (FIRST_REST * 2_u32.pow(doublings.min(MOST_DOUBLINGS))).min(LONGEST_UNSTATED_REST)
}
