use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::oneshot;

const FEWEST_SLOTS: usize = 8;
const SLOTS_PER_PROCESSOR: usize = 2;

#[derive(Clone)]
pub(super) struct TurnAdmission {
    slots: usize,
    queue: Arc<Mutex<Queue>>,
}

#[derive(Default)]
struct Queue {
    running: HashMap<String, usize>,
    waiting: VecDeque<Waiting>,
}

struct Waiting {
    owner: String,
    start: oneshot::Sender<TurnSlot>,
}

pub(super) struct TurnSlot {
    admission: TurnAdmission,
    owner: String,
}

impl Default for TurnAdmission {
    fn default() -> Self {
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        Self {
            slots: FEWEST_SLOTS.max(SLOTS_PER_PROCESSOR * processors),
            queue: Arc::default(),
        }
    }
}

impl Queue {
    fn running(&self, owner: &str) -> usize {
        self.running.get(owner).copied().unwrap_or(0)
    }

    fn start(&mut self, owner: &str) {
        *self.running.entry(owner.to_owned()).or_default() += 1;
    }

    fn end(&mut self, owner: &str) {
        let left = self.running(owner).saturating_sub(1);
        if left == 0 {
            self.running.remove(owner);
        } else {
            self.running.insert(owner.to_owned(), left);
        }
    }

    fn start_next(&mut self) -> Option<Waiting> {
        self.waiting.retain(|waiting| !waiting.start.is_closed());
        let (place, _) = self
            .waiting
            .iter()
            .enumerate()
            .min_by_key(|(place, waiting)| (self.running(&waiting.owner), *place))?;
        let next = self.waiting.remove(place)?;
        self.start(&next.owner);
        Some(next)
    }
}

impl TurnAdmission {
    pub(super) async fn slot(&self, owner: &str) -> TurnSlot {
        loop {
            match self.free_slot(owner) {
                Ok(slot) => return slot,
                Err(started) => {
                    if let Ok(slot) = started.await {
                        return slot;
                    }
                }
            }
        }
    }

    fn free_slot(&self, owner: &str) -> Result<TurnSlot, oneshot::Receiver<TurnSlot>> {
        let mut queue = self.queue();
        if queue.running.values().sum::<usize>() < self.slots {
            queue.start(owner);
            return Ok(self.slot_of(owner));
        }
        let (start, started) = oneshot::channel();
        queue.waiting.push_back(Waiting {
            owner: owner.to_owned(),
            start,
        });
        Err(started)
    }

    fn slot_of(&self, owner: &str) -> TurnSlot {
        TurnSlot {
            admission: self.clone(),
            owner: owner.to_owned(),
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for TurnSlot {
    fn drop(&mut self) {
        let next = {
            let mut queue = self.admission.queue();
            queue.end(&self.owner);
            queue.start_next()
        };
        if let Some(Waiting { owner, start }) = next {
            let unclaimed = start.send(self.admission.slot_of(&owner));
            drop(unclaimed);
        }
    }
}
