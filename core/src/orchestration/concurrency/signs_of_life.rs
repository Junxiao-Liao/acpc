use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

#[derive(Clone)]
pub(crate) struct SignsOfLife {
    last: watch::Sender<Instant>,
    leader: Option<Arc<LeaderOfWorker>>,
}

struct LeaderOfWorker {
    signs: SignsOfLife,
    _worker_is_running: watch::Receiver<Instant>,
}

impl Drop for LeaderOfWorker {
    fn drop(&mut self) {
        self.signs.show();
    }
}

impl SignsOfLife {
    pub(crate) fn new() -> Self {
        Self {
            last: watch::Sender::new(Instant::now()),
            leader: None,
        }
    }

    pub(crate) fn of_new_worker(&self) -> Self {
        Self {
            leader: Some(Arc::new(LeaderOfWorker {
                signs: self.clone(),
                _worker_is_running: self.last.subscribe(),
            })),
            ..Self::new()
        }
    }

    pub(crate) fn show(&self) {
        self.last.send_replace(Instant::now());
        if let Some(leader) = self.leader.as_ref() {
            leader.signs.show();
        }
    }

    pub(crate) async fn missing_for(&self, limit: Duration, waits_for_others: impl Fn() -> bool) {
        loop {
            let left = limit.saturating_sub(self.last.borrow().elapsed());
            if left.is_zero() {
                let runs_workers = self.last.receiver_count() > 0;
                if !runs_workers && !waits_for_others() {
                    return;
                }
                self.show();
            }
            tokio::time::sleep(left).await;
        }
    }
}
