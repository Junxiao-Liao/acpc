use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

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
    let result = timeout(Duration::from_secs(3), async {
        let stdout = child.stdout.take()?;
        let mut bytes = Vec::new();
        stdout.take(4097).read_to_end(&mut bytes).await.ok()?;
        let success = child.wait().await.ok()?.success();
        Some((bytes, success))
    })
    .await;
    match result {
        Ok(Some((bytes, true))) if bytes.len() <= 4096 => String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.is_empty()),
        Ok(_) => None,
        Err(_) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            None
        }
    }
}
