use std::time::{Duration, Instant};

pub const LONGEST_WAIT: Duration = Duration::from_secs(45);
pub(crate) const LONGER_THAN_A_TEST_WAITS: Duration = Duration::from_secs(90);
pub const LOG_WAIT_VARIABLE: &str = "ACPC_LOG_WAIT_SECS";
pub(crate) const LONGER_THAN_THE_LOG_NEEDS: &str = "40";
const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(20);
const LONGER_THAN_EARLY_ANSWERS_ARE_IGNORED: Duration = Duration::from_millis(400);
const LONGER_THAN_A_MESSAGE_STAYS: Duration = Duration::from_secs(5);
const LONGER_THAN_ENDED_WORK_MAY_STAY: Duration = Duration::from_secs(9);

pub fn at_least_the_longest_wait(timeout_secs: u64) -> Duration {
    Duration::from_secs(timeout_secs).max(LONGEST_WAIT)
}

pub async fn wait_until<T>(
    awaited: &str,
    look: impl AsyncFnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    wait_at_most(LONGEST_WAIT, awaited, look).await
}

pub async fn wait_at_most<T>(
    longest: Duration,
    awaited: &str,
    mut look: impl AsyncFnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let deadline = Instant::now() + longest;
    loop {
        match look().await {
            Ok(found) => return Ok(found),
            Err(seen) if Instant::now() >= deadline => {
                anyhow::bail!("timed out waiting for {awaited}; last seen: {seen:#}")
            }
            Err(_) => tokio::time::sleep(TIME_BETWEEN_LOOKS).await,
        }
    }
}

pub async fn wait_until_early_answers_count() {
    tokio::time::sleep(LONGER_THAN_EARLY_ANSWERS_ARE_IGNORED).await;
}

pub async fn wait_until_a_message_would_be_gone() {
    tokio::time::sleep(LONGER_THAN_A_MESSAGE_STAYS).await;
}

pub async fn wait_until_ended_work_would_be_hidden() {
    tokio::time::sleep(LONGER_THAN_ENDED_WORK_MAY_STAY).await;
}
