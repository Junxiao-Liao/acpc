use std::time::Duration;

use acpc_protocol::orchestration::ResearchDepth;

use crate::orchestration::concurrency::seconds_from_environment;

const NEW_WORK_SECS_ENV: &str = "ACPC_RESEARCH_NEW_WORK_SECS";
const END_SECS_ENV: &str = "ACPC_RESEARCH_END_SECS";

#[derive(Clone, Copy)]
pub(crate) enum ResearchTeam {
    OneAgent,
    WithWorkers,
}

#[derive(Clone, Copy)]
pub(crate) struct ResearchLimits {
    pub questions: usize,
    pub workers_at_once: usize,
    pub workers_in_total: usize,
    pub passages: usize,
    pub checks_at_once: usize,
    pub new_work: Duration,
    pub end: Duration,
}

impl ResearchLimits {
    pub(super) fn of(depth: ResearchDepth, team: ResearchTeam) -> Self {
        let limits = match depth {
            ResearchDepth::Standard => Self {
                questions: 12,
                workers_at_once: 3,
                workers_in_total: 8,
                passages: 60,
                checks_at_once: 2,
                new_work: Duration::from_mins(12),
                end: Duration::from_hours(1),
            },
            ResearchDepth::Deep => Self {
                questions: 24,
                workers_at_once: 6,
                workers_in_total: 24,
                passages: 120,
                checks_at_once: 4,
                new_work: Duration::from_mins(40),
                end: Duration::from_hours(3),
            },
        };
        let limits = match team {
            ResearchTeam::WithWorkers => limits,
            ResearchTeam::OneAgent => Self {
                workers_at_once: 0,
                workers_in_total: 0,
                checks_at_once: 1,
                ..limits
            },
        };
        Self {
            new_work: seconds_from_environment(NEW_WORK_SECS_ENV).unwrap_or(limits.new_work),
            end: seconds_from_environment(END_SECS_ENV).unwrap_or(limits.end),
            ..limits
        }
    }

    pub(crate) fn one_agent(&self) -> bool {
        self.workers_in_total == 0
    }
}
