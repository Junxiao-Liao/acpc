use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

pub(crate) struct WorkClock {
    paused: watch::Sender<bool>,
}

impl WorkClock {
    pub(crate) fn new() -> Self {
        Self {
            paused: watch::Sender::new(false),
        }
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.paused.send_if_modified(|current| {
            let changed = *current != paused;
            *current = paused;
            changed
        });
    }

    pub(crate) fn time_used_up(&self, limit: Duration) -> impl Future<Output = ()> + use<> {
        wait_for_working_time(limit, self.paused.subscribe())
    }
}

async fn wait_for_working_time(limit: Duration, mut paused: watch::Receiver<bool>) {
    let mut left = limit;
    loop {
        let is_paused = *paused.borrow_and_update();
        let since = Instant::now();
        tokio::select! {
            _ = tokio::time::sleep(left), if !is_paused => return,
            changed = paused.changed() => {
                if !is_paused {
                    left = left.saturating_sub(since.elapsed());
                }
                if changed.is_err() {
                    return std::future::pending().await;
                }
            }
        }
    }
}
