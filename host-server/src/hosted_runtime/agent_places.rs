use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sysinfo::System;
use tokio::sync::{oneshot, watch};

const KEPT_FOR_THE_SERVER_MB: u64 = 512;
const BYTES_PER_MB: u64 = 1024 * 1024;

#[derive(Clone)]
pub(crate) struct AgentPlaces {
    memory_mb: u64,
    queue: Arc<Mutex<Queue>>,
    somebody_waits: watch::Sender<bool>,
}

#[derive(Default)]
struct Queue {
    running: HashMap<String, usize>,
    memory_in_use_mb: u64,
    waiting: VecDeque<Waiting>,
}

#[derive(Clone)]
struct Need {
    owner: String,
    memory_mb: u64,
}

struct Waiting {
    need: Need,
    start: oneshot::Sender<AgentPlace>,
    ahead: watch::Sender<usize>,
}

pub(crate) struct AgentPlace {
    places: AgentPlaces,
    need: Need,
}

pub(super) fn memory_for_agents_mb() -> u64 {
    let mut system = System::new();
    system.refresh_memory();
    let whole = system
        .cgroup_limits()
        .map_or_else(|| system.total_memory(), |limits| limits.total_memory);
    (whole / BYTES_PER_MB).saturating_sub(KEPT_FOR_THE_SERVER_MB)
}

impl Queue {
    fn running(&self, owner: &str) -> usize {
        self.running.get(owner).copied().unwrap_or(0)
    }

    fn has_room_for(&self, need: &Need, memory_mb: u64) -> bool {
        self.running.is_empty() || self.memory_in_use_mb + need.memory_mb <= memory_mb
    }

    fn start(&mut self, need: &Need) {
        *self.running.entry(need.owner.clone()).or_default() += 1;
        self.memory_in_use_mb += need.memory_mb;
    }

    fn end(&mut self, need: &Need) {
        self.memory_in_use_mb = self.memory_in_use_mb.saturating_sub(need.memory_mb);
        let left = self.running(&need.owner).saturating_sub(1);
        if left == 0 {
            self.running.remove(&need.owner);
        } else {
            self.running.insert(need.owner.clone(), left);
        }
    }

    fn order(&self) -> Vec<usize> {
        let mut turns_before: HashMap<&str, usize> = HashMap::new();
        let mut order: Vec<_> = self
            .waiting
            .iter()
            .enumerate()
            .map(|(place, waiting)| {
                let owner = waiting.need.owner.as_str();
                let before = turns_before
                    .entry(owner)
                    .or_insert_with(|| self.running(owner));
                let rank = (*before, place);
                *before += 1;
                rank
            })
            .collect();
        order.sort_unstable();
        order.into_iter().map(|(_, place)| place).collect()
    }

    fn start_next(&mut self, memory_mb: u64) -> Option<Waiting> {
        self.waiting.retain(|waiting| !waiting.start.is_closed());
        let next = self.order().first().copied()?;
        if !self.has_room_for(&self.waiting.get(next)?.need, memory_mb) {
            return None;
        }
        let next = self.waiting.remove(next)?;
        self.start(&next.need);
        Some(next)
    }

    fn tell_places(&self) {
        for (ahead, place) in self.order().into_iter().enumerate() {
            if let Some(waiting) = self.waiting.get(place) {
                waiting.ahead.send_if_modified(|known| {
                    let changed = *known != ahead;
                    *known = ahead;
                    changed
                });
            }
        }
    }
}

impl AgentPlaces {
    pub(super) fn new(memory_mb: u64) -> Self {
        Self {
            memory_mb,
            queue: Arc::default(),
            somebody_waits: watch::Sender::new(false),
        }
    }

    pub(crate) fn somebody_waits(&self) -> watch::Receiver<bool> {
        self.somebody_waits.subscribe()
    }

    pub(crate) fn take(
        &self,
        owner: &str,
        memory_mb: u64,
        tell_ahead: impl Fn(usize) + Send,
    ) -> impl Future<Output = AgentPlace> + Send {
        let need = Need {
            owner: owner.to_owned(),
            memory_mb,
        };
        let (start, mut started) = oneshot::channel();
        let (ahead, mut place_in_line) = watch::channel(usize::MAX);
        self.queue()
            .waiting
            .push_back(Waiting { need, start, ahead });
        self.start_all_that_fit();
        let leaving = LeavesTheLine(self.clone());
        async move {
            let _leaving = leaving;
            loop {
                tokio::select! {
                    biased;
                    place = &mut started => match place {
                        Ok(place) => return place,
                        Err(_) => std::future::pending().await,
                    },
                    Ok(()) = place_in_line.changed() => {
                        tell_ahead(*place_in_line.borrow_and_update());
                    }
                }
            }
        }
    }

    fn start_all_that_fit(&self) {
        let mut starting = Vec::new();
        let somebody_waits = {
            let mut queue = self.queue();
            while let Some(next) = queue.start_next(self.memory_mb) {
                starting.push(next);
            }
            queue.tell_places();
            !queue.waiting.is_empty()
        };
        self.somebody_waits.send_if_modified(|known| {
            let changed = *known != somebody_waits;
            *known = somebody_waits;
            changed
        });
        for Waiting { need, start, .. } in starting {
            let unclaimed = start.send(AgentPlace {
                places: self.clone(),
                need,
            });
            drop(unclaimed);
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct LeavesTheLine(AgentPlaces);

impl Drop for LeavesTheLine {
    fn drop(&mut self) {
        self.0.start_all_that_fit();
    }
}

impl Drop for AgentPlace {
    fn drop(&mut self) {
        self.places.queue().end(&self.need);
        self.places.start_all_that_fit();
    }
}
