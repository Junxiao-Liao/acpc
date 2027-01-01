use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::anyhow;
use pprof::{Frames, ProfilerGuard};

use super::SampledStack;
use crate::orchestration::new_cpu_profile_directory;

const START_OF_THE_MAIN_THREAD: &str = "std::rt::lang_start";

static SAMPLER_FILES: OnceLock<PathBuf> = OnceLock::new();

pub(super) struct Sampler {
    guard: ProfilerGuard<'static>,
}

impl Sampler {
    pub(super) fn start(samples_per_second: u16) -> anyhow::Result<Self> {
        keep_sampler_files_in_an_own_folder()?;
        Ok(Self {
            guard: ProfilerGuard::new(samples_per_second.into())?,
        })
    }

    pub(super) fn finish(self) -> anyhow::Result<Vec<SampledStack>> {
        let report = self.guard.report().build()?;
        drop(self.guard);
        Ok(named_by_thread(report.data))
    }
}

pub(super) const fn check_available() -> anyhow::Result<()> {
    Ok(())
}

pub(super) fn remove_sampler_files() {
    if let Some(folder) = SAMPLER_FILES.get() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

fn keep_sampler_files_in_an_own_folder() -> anyhow::Result<()> {
    if SAMPLER_FILES.get().is_some() {
        return Ok(());
    }
    let folder = new_cpu_profile_directory()?;
    tempfile::env::override_temp_dir(&folder)
        .map_err(|other| anyhow!(other.display().to_string()))?;
    let _ = SAMPLER_FILES.set(folder);
    Ok(())
}

fn named_by_thread(sampled: HashMap<Frames, isize>) -> Vec<SampledStack> {
    let stacks: Vec<(u64, SampledStack)> = sampled
        .into_iter()
        .filter_map(|(sampled, samples)| {
            let stack = SampledStack {
                frames: function_names(&sampled),
                thread: sampled.thread_name,
                samples: u64::try_from(samples).ok()?,
            };
            Some((sampled.thread_id, stack))
        })
        .collect();
    let names = names_of_unnamed_threads(&stacks);
    stacks
        .into_iter()
        .map(|(id, mut stack)| {
            if let Some(name) = names.get(&id) {
                stack.thread.clone_from(name);
            }
            stack
        })
        .collect()
}

fn function_names(sampled: &Frames) -> Vec<String> {
    sampled
        .frames
        .iter()
        .rev()
        .flat_map(|inlined| inlined.iter().rev())
        .map(|function| function.name().replace(';', ":"))
        .collect()
}

fn names_of_unnamed_threads(stacks: &[(u64, SampledStack)]) -> HashMap<u64, String> {
    let is_unnamed = |stack: &SampledStack| stack.thread.bytes().all(|byte| byte.is_ascii_digit());
    let mut samples: HashMap<u64, u64> = HashMap::new();
    let mut main = HashSet::new();
    for (id, stack) in stacks.iter().filter(|(_, stack)| is_unnamed(stack)) {
        *samples.entry(*id).or_default() += stack.samples;
        if stack
            .frames
            .iter()
            .any(|name| name.starts_with(START_OF_THE_MAIN_THREAD))
        {
            main.insert(*id);
        }
    }
    let mut busiest_first: Vec<(u64, u64)> = samples.into_iter().collect();
    busiest_first.sort_unstable_by_key(|(id, samples)| (std::cmp::Reverse(*samples), *id));
    let numbered = busiest_first
        .iter()
        .filter(|(id, _)| !main.contains(id))
        .zip(1..)
        .map(|((id, _), number)| (*id, format!("thread-{number}")));
    main.iter()
        .map(|id| (*id, "main".to_owned()))
        .chain(numbered)
        .collect()
}
