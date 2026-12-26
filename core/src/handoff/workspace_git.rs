use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{ChildStdout, Command};
use tokio::time::timeout;

use crate::prompts;

const SHOWN_BYTES: usize = 32 * 1024;
const LONGEST_WAIT: Duration = Duration::from_secs(30);

pub(crate) async fn snapshot(local_cwd: &Path) -> (Option<String>, Option<String>) {
    let status = git_output(
        local_cwd,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    )
    .await;
    let diff = git_output(
        local_cwd,
        &[
            "diff",
            "--stat",
            "--no-ext-diff",
            "--no-textconv",
            "HEAD",
            "--",
        ],
    )
    .await;
    (status, diff)
}

async fn git_output(cwd: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-c")
        .arg("core.fsmonitor=false")
        .arg("--no-optional-locks")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let answer = timeout(LONGEST_WAIT, async {
        let shown = first_lines(stdout).await.ok()?;
        child.wait().await.ok()?.success().then_some(shown)
    })
    .await;
    match answer {
        Ok(shown) => shown.filter(|text| !text.is_empty()),
        Err(_) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            Some(prompts::GIT_STATE_UNKNOWN.trim_end().to_owned())
        }
    }
}

async fn first_lines(stdout: ChildStdout) -> std::io::Result<String> {
    let mut lines = BufReader::new(stdout).split(b'\n');
    let mut shown = String::new();
    let mut left_out = 0usize;
    while let Some(line) = lines.next_segment().await? {
        if left_out == 0 && shown.len() + line.len() < SHOWN_BYTES {
            shown.push_str(&String::from_utf8_lossy(&line));
            shown.push('\n');
        } else {
            left_out += 1;
        }
    }
    if left_out > 0 {
        shown.push_str(&format!("… {left_out} more lines\n"));
    }
    Ok(shown)
}
