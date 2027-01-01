mod folded_stacks;
#[cfg(not(unix))]
#[path = "no_sampler.rs"]
mod sampler;
#[cfg(unix)]
mod sampler;

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::ensure;
use rust_i18n::t;
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::strings::CPU_PROFILE_IS_RUNNING;
use super::{log_writer, now_ms};
use crate::db::log_database::CpuProfile;
use folded_stacks::folded_stacks;
use sampler::{Sampler, check_available, remove_sampler_files};

pub const CPU_PROFILE_SECONDS: u16 = 30;
pub const LONGEST_CPU_PROFILE_SECONDS: u16 = 300;

const SAMPLES_PER_SECOND: u16 = 99;
const MOST_STACK_BYTES: usize = 1024 * 1024;
const LONGEST_WAIT_AT_THE_END: Duration = Duration::from_secs(10);

pub type SavedCpuProfile = anyhow::Result<PathBuf>;

struct SampledStack {
    thread: String,
    frames: Vec<String>,
    samples: u64,
}

static RUNNING: Mutex<Option<JoinHandle<Option<SavedCpuProfile>>>> = Mutex::new(None);
static PROGRAM_ENDS: LazyLock<CancellationToken> = LazyLock::new(CancellationToken::new);

pub fn start_cpu_profile(seconds: u16) -> anyhow::Result<oneshot::Receiver<SavedCpuProfile>> {
    check_available()?;
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    ensure!(
        running.as_ref().is_none_or(JoinHandle::is_finished),
        t!(CPU_PROFILE_IS_RUNNING).into_owned()
    );
    let (saved, is_saved) = oneshot::channel();
    *running = Some(tokio::spawn(run(
        Duration::from_secs(seconds.into()),
        saved,
    )));
    Ok(is_saved)
}

async fn run(length: Duration, saved: oneshot::Sender<SavedCpuProfile>) -> Option<SavedCpuProfile> {
    let result = take_and_save(length).await;
    if PROGRAM_ENDS.is_cancelled() {
        return Some(result);
    }
    let _ = saved.send(result);
    None
}

pub async fn finish_cpu_profile() -> Option<SavedCpuProfile> {
    let running = RUNNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()?;
    PROGRAM_ENDS.cancel();
    let saved = timeout(LONGEST_WAIT_AT_THE_END, running).await;
    remove_sampler_files();
    saved.ok()?.ok()?
}

async fn take_and_save(length: Duration) -> SavedCpuProfile {
    let sampler = spawn_blocking(|| Sampler::start(SAMPLES_PER_SECOND)).await??;
    let started_at_ms = now_ms();
    let started = Instant::now();
    tokio::select! {
        () = tokio::time::sleep(length) => {}
        () = PROGRAM_ENDS.cancelled() => {}
    }
    let duration_ms = i64::try_from(started.elapsed().as_millis())?;
    let (samples, stacks) = spawn_blocking(move || {
        let stacks = sampler.finish()?;
        let samples = stacks.iter().map(|stack| stack.samples).sum::<u64>();
        anyhow::Ok((samples, folded_stacks(&stacks, MOST_STACK_BYTES)))
    })
    .await??;
    log_writer::save_cpu_profile(CpuProfile {
        started_at_ms,
        duration_ms,
        samples_per_second: SAMPLES_PER_SECOND.into(),
        samples: i64::try_from(samples)?,
        stacks,
    })
    .await
}
