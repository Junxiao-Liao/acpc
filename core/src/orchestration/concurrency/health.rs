use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use acpc_protocol::orchestration::FailureKind;
use tokio::time::Instant;

use super::CountedAgent;
use crate::failure::Failure;

const CRASHES_BEFORE_A_COOLDOWN: usize = 3;
const CRASHES_COUNT_FOR: Duration = Duration::from_mins(2);
const CRASH_COOLDOWN: Duration = Duration::from_secs(30);

const LIMIT_COOLDOWN: Duration = Duration::from_secs(30);
const UNKNOWN_MODEL_COOLDOWN: Duration = Duration::from_mins(30);
const LOGIN_COOLDOWN: Duration = Duration::from_mins(5);

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum CoolingTarget {
    Harness(String),
    Candidate(CountedAgent),
}

#[derive(Clone)]
struct Cooldown {
    began: Instant,
    until: Instant,
    reason: String,
    passes_by_itself: bool,
}

#[derive(Clone)]
pub(crate) struct CoolingDown {
    pub left: Duration,
    pub reason: String,
    pub passes_by_itself: bool,
}

impl CoolingDown {
    pub(crate) fn seconds_left(&self) -> u64 {
        self.left.as_secs().max(1)
    }
}

#[derive(Default)]
pub(super) struct CandidateHealth {
    cooldowns: BTreeMap<CoolingTarget, Cooldown>,
    crashes: BTreeMap<String, Vec<Instant>>,
}

impl CandidateHealth {
    pub(super) fn cooling_down(&self, agent: &CountedAgent, now: Instant) -> Option<CoolingDown> {
        [
            CoolingTarget::Harness(agent.harness_id.clone()),
            CoolingTarget::Candidate(agent.clone()),
        ]
        .iter()
        .filter_map(|target| self.cooldowns.get(target))
        .filter(|cooldown| cooldown.until > now)
        .max_by_key(|cooldown| cooldown.until)
        .map(|cooldown| CoolingDown {
            left: cooldown.until - now,
            reason: cooldown.reason.clone(),
            passes_by_itself: cooldown.passes_by_itself,
        })
    }

    pub(super) fn record_success(&mut self, agent: &CountedAgent, started: Instant) {
        self.crashes.remove(&agent.harness_id);
        let harness = CoolingTarget::Harness(agent.harness_id.clone());
        let candidate = CoolingTarget::Candidate(agent.clone());
        self.cooldowns.retain(|target, cooldown| {
            let concerns_agent = *target == harness || *target == candidate;
            let is_over = cooldown.passes_by_itself || cooldown.began <= started;
            !(concerns_agent && is_over)
        });
    }

    pub(super) fn record_failure(&mut self, agent: CountedAgent, failure: &Failure, now: Instant) {
        let target = match failure.kind {
            FailureKind::LimitReached | FailureKind::ModelUnavailable => {
                CoolingTarget::Candidate(agent)
            }
            FailureKind::SignInNeeded | FailureKind::StartRefused | FailureKind::HarnessLost => {
                CoolingTarget::Harness(agent.harness_id)
            }
            _ => return,
        };
        let stated = failure.retry_at.map(time_left);
        let cooldown = match failure.kind {
            FailureKind::HarnessLost => self.cooldown_after_crash(&target, now),
            FailureKind::ModelUnavailable => stated.or(Some(UNKNOWN_MODEL_COOLDOWN)),
            FailureKind::SignInNeeded => stated.or(Some(LOGIN_COOLDOWN)),
            _ => stated.or(Some(LIMIT_COOLDOWN)),
        };
        if let Some(cooldown) = cooldown {
            self.cool_down(
                target,
                Cooldown {
                    began: now,
                    until: now + cooldown,
                    reason: failure.reason(),
                    passes_by_itself: failure.kind.passes_by_itself(),
                },
            );
        }
    }

    pub(super) fn record_rate_limit_pause(
        &mut self,
        agent: CountedAgent,
        until: SystemTime,
        reason: String,
        now: Instant,
    ) {
        self.cool_down(
            CoolingTarget::Candidate(agent),
            Cooldown {
                began: now,
                until: now + time_left(until),
                reason,
                passes_by_itself: true,
            },
        );
    }

    fn cool_down(&mut self, target: CoolingTarget, cooldown: Cooldown) {
        let lasts_longer = self
            .cooldowns
            .get(&target)
            .is_none_or(|known| known.until < cooldown.until);
        if lasts_longer {
            self.cooldowns.insert(target, cooldown);
        }
    }

    fn cooldown_after_crash(&mut self, target: &CoolingTarget, now: Instant) -> Option<Duration> {
        let CoolingTarget::Harness(harness_id) = target else {
            return None;
        };
        let crashes = self.crashes.entry(harness_id.clone()).or_default();
        crashes.retain(|crashed_at| now.duration_since(*crashed_at) < CRASHES_COUNT_FOR);
        crashes.push(now);
        (crashes.len() >= CRASHES_BEFORE_A_COOLDOWN).then_some(CRASH_COOLDOWN)
    }
}

fn time_left(until: SystemTime) -> Duration {
    until.duration_since(SystemTime::now()).unwrap_or_default()
}
