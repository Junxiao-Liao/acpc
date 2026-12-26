use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

#[derive(Clone, Copy)]
struct ClockReading {
    before: Duration,
    running_since: Option<Instant>,
}

impl ClockReading {
    fn worked(&self) -> Duration {
        let running = self
            .running_since
            .map_or(Duration::ZERO, |since| since.elapsed());
        self.before + running
    }
}

#[derive(Clone)]
pub(crate) struct WorkClock {
    reading: watch::Sender<ClockReading>,
}

impl WorkClock {
    pub(crate) fn new() -> Self {
        Self {
            reading: watch::Sender::new(ClockReading {
                before: Duration::ZERO,
                running_since: Some(Instant::now()),
            }),
        }
    }

    pub(crate) fn worked(&self) -> Duration {
        self.reading.borrow().worked()
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.reading.send_if_modified(|current| {
            let changed = current.running_since.is_none() != paused;
            if changed {
                *current = ClockReading {
                    before: current.worked(),
                    running_since: (!paused).then(Instant::now),
                };
            }
            changed
        });
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.reading.borrow().running_since.is_none()
    }

    pub(crate) fn time_used_up(&self, limit: Duration) -> impl Future<Output = ()> + use<> {
        wait_for_working_time(limit + self.worked(), self.reading.subscribe())
    }
}

async fn wait_for_working_time(limit: Duration, mut reading: watch::Receiver<ClockReading>) {
    loop {
        let current = *reading.borrow_and_update();
        let left = limit.saturating_sub(current.worked());
        tokio::select! {
            _ = tokio::time::sleep(left), if current.running_since.is_some() => return,
            changed = reading.changed() => {
                if changed.is_err() {
                    return std::future::pending().await;
                }
            }
        }
    }
}

pub(crate) fn seconds_from_environment(name: &str) -> Option<Duration> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
}
