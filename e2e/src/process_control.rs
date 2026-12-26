use std::collections::HashMap;

use process_wrap::tokio::{CommandWrap, KillOnDrop};
pub use sysinfo::Signal;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub fn wrapped_command(command: tokio::process::Command) -> CommandWrap {
    let mut wrapped = CommandWrap::from(command);
    wrapped.wrap(KillOnDrop);
    apply_process_tree_wrappers(&mut wrapped);
    wrapped
}

#[cfg(unix)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::JobObject;

    wrapped.wrap(JobObject);
}

#[cfg(not(any(unix, windows)))]
fn apply_process_tree_wrappers(_wrapped: &mut CommandWrap) {}

#[cfg(unix)]
pub(crate) async fn termination_signal() {
    use tokio::signal::unix::{SignalKind, signal};

    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            terminate.recv().await;
        }
        Err(_) => std::future::pending().await,
    }
}

#[cfg(not(unix))]
pub(crate) async fn termination_signal() {
    std::future::pending::<()>().await;
}

fn system_for(pid: u32) -> System {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    system
}

fn system_with_all_processes() -> System {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    system
}

pub fn process_alive(pid: u32) -> bool {
    system_for(pid).process(Pid::from_u32(pid)).is_some()
}

pub fn kill_process(pid: u32) -> bool {
    system_for(pid)
        .process(Pid::from_u32(pid))
        .is_some_and(sysinfo::Process::kill)
}

pub fn send_signal(pid: u32, signal: Signal) -> bool {
    system_for(pid)
        .process(Pid::from_u32(pid))
        .and_then(|process| process.kill_with(signal))
        .unwrap_or(false)
}

pub fn fd_count(pid: u32) -> Option<usize> {
    system_for(pid).process(Pid::from_u32(pid))?.open_files()
}

pub fn rss_bytes(pid: u32) -> Option<u64> {
    Some(system_for(pid).process(Pid::from_u32(pid))?.memory())
}

pub fn process_start_time(pid: u32) -> Option<u64> {
    Some(system_for(pid).process(Pid::from_u32(pid))?.start_time())
}

#[derive(Debug, Clone)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub rss_bytes: u64,
    pub start_time: u64,
}

pub fn descendant_pids(pid: u32) -> Vec<u32> {
    let mut result = process_tree(pid)
        .into_iter()
        .map(|process| process.pid)
        .collect::<Vec<_>>();
    result.retain(|child| *child != pid);
    result
}

pub fn process_tree(root_pid: u32) -> Vec<ProcessSnapshot> {
    let system = system_with_all_processes();
    let mut parents = HashMap::new();
    let mut snapshots = HashMap::new();
    for (pid, process) in system.processes() {
        let pid = pid.as_u32();
        parents.insert(pid, process.parent().map(|parent| parent.as_u32()));
        snapshots.insert(
            pid,
            ProcessSnapshot {
                pid,
                parent_pid: process.parent().map(|parent| parent.as_u32()),
                name: process.name().to_string_lossy().into_owned(),
                rss_bytes: process.memory(),
                start_time: process.start_time(),
            },
        );
    }
    let mut members = vec![root_pid];
    let mut frontier = vec![root_pid];
    while let Some(parent) = frontier.pop() {
        for (child, child_parent) in &parents {
            if *child_parent == Some(parent) && !members.contains(child) {
                members.push(*child);
                frontier.push(*child);
            }
        }
    }
    members
        .into_iter()
        .filter_map(|pid| snapshots.get(&pid).cloned())
        .collect()
}
