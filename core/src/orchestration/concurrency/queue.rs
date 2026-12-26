use std::collections::BTreeMap;

use tokio::sync::oneshot;

use super::CountedAgent;
use crate::registry::ConcurrencyLimit;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Precedence {
    Resuming,
    Starting,
}

enum TurnState {
    Running,
    Paused,
    Queued {
        place: (Precedence, u64),
        waiting: Vec<oneshot::Sender<()>>,
    },
}

struct AgentTurn {
    agent: CountedAgent,
    state: TurnState,
}

pub(super) struct QueuePlace {
    pub limit: ConcurrencyLimit,
    pub ready: oneshot::Receiver<()>,
}

#[derive(Default)]
pub(super) struct TurnQueue {
    limits: Vec<ConcurrencyLimit>,
    turns: BTreeMap<u64, AgentTurn>,
    last_id: u64,
    last_place: u64,
}

impl TurnQueue {
    pub(super) fn enter(&mut self, agent: CountedAgent) -> (u64, Option<QueuePlace>) {
        self.last_id += 1;
        let id = self.last_id;
        self.turns.insert(
            id,
            AgentTurn {
                agent,
                state: TurnState::Paused,
            },
        );
        (id, self.run_or_queue(id, Precedence::Starting))
    }

    pub(super) fn resume(&mut self, id: u64) -> Option<QueuePlace> {
        self.run_or_queue(id, Precedence::Resuming)
    }

    pub(super) fn pause(&mut self, id: u64) {
        if let Some(turn) = self.turns.get_mut(&id) {
            tell_waiting(std::mem::replace(&mut turn.state, TurnState::Paused));
        }
        self.start_waiting_turns();
    }

    pub(super) fn leave(&mut self, id: u64) {
        self.turns.remove(&id);
        self.start_waiting_turns();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    pub(super) fn set_limits(&mut self, limits: Vec<ConcurrencyLimit>) {
        self.limits = limits;
        self.start_waiting_turns();
    }

    pub(super) fn free_slots(&self, agent: &CountedAgent) -> Option<u32> {
        self.limits
            .iter()
            .filter(|limit| agent.counts_towards(limit))
            .map(|limit| limit.max_concurrent.saturating_sub(self.running(limit)))
            .min()
    }

    pub(super) fn agent(&self, id: u64) -> Option<&CountedAgent> {
        self.turns.get(&id).map(|turn| &turn.agent)
    }

    fn run_or_queue(&mut self, id: u64, precedence: Precedence) -> Option<QueuePlace> {
        let turn = self.turns.get(&id)?;
        if matches!(turn.state, TurnState::Running) {
            return None;
        }
        let full = self.full_limit(&turn.agent).cloned();
        self.last_place += 1;
        let place = (precedence, self.last_place);
        let turn = self.turns.get_mut(&id)?;
        let Some(limit) = full else {
            tell_waiting(std::mem::replace(&mut turn.state, TurnState::Running));
            return None;
        };
        let (sender, ready) = oneshot::channel();
        match &mut turn.state {
            TurnState::Queued { waiting, .. } => waiting.push(sender),
            state => {
                *state = TurnState::Queued {
                    place,
                    waiting: vec![sender],
                };
            }
        }
        Some(QueuePlace { limit, ready })
    }

    fn start_waiting_turns(&mut self) {
        let mut waiting: Vec<_> = self
            .turns
            .iter()
            .filter_map(|(id, turn)| match turn.state {
                TurnState::Queued { place, .. } => Some((place, *id)),
                TurnState::Running | TurnState::Paused => None,
            })
            .collect();
        waiting.sort_unstable();
        for (_, id) in waiting {
            let has_room = self
                .turns
                .get(&id)
                .is_some_and(|turn| self.full_limit(&turn.agent).is_none());
            if has_room && let Some(turn) = self.turns.get_mut(&id) {
                tell_waiting(std::mem::replace(&mut turn.state, TurnState::Running));
            }
        }
    }

    fn full_limit(&self, agent: &CountedAgent) -> Option<&ConcurrencyLimit> {
        self.limits
            .iter()
            .filter(|limit| agent.counts_towards(limit))
            .find(|limit| self.running(limit) >= limit.max_concurrent)
    }

    fn running(&self, limit: &ConcurrencyLimit) -> u32 {
        let running = self
            .turns
            .values()
            .filter(|turn| matches!(turn.state, TurnState::Running))
            .filter(|turn| turn.agent.counts_towards(limit))
            .count();
        u32::try_from(running).unwrap_or(u32::MAX)
    }
}

fn tell_waiting(previous: TurnState) {
    if let TurnState::Queued { waiting, .. } = previous {
        for waiting in waiting {
            let _ = waiting.send(());
        }
    }
}
