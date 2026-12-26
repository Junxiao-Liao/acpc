use std::path::Path;

pub(super) const OWNER_LABEL: &str = "io.acpc.owner";

const START_TIME_AFTER_NAME: usize = 19;

pub(super) fn this_process() -> String {
    label_of(std::process::id()).unwrap_or_else(|| std::process::id().to_string())
}

pub(super) fn is_alive(owner: &str) -> bool {
    owner
        .split_once(':')
        .and_then(|(pid, _)| pid.parse().ok())
        .and_then(label_of)
        .is_some_and(|living| living == owner)
}

fn label_of(pid: u32) -> Option<String> {
    let stat = std::fs::read_to_string(Path::new("/proc").join(pid.to_string()).join("stat"));
    let stat = stat.ok()?;
    let (_, after_name) = stat.rsplit_once(')')?;
    let started = after_name.split_whitespace().nth(START_TIME_AFTER_NAME)?;
    Some(format!("{pid}:{started}"))
}
