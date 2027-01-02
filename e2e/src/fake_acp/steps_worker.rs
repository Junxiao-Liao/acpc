use std::sync::Arc;

use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::fake_acp_runtime::{Shared, StepContext, expand_with_vars};
use crate::fake_acp_spec::WorkerCommandStep;
use crate::waiting::LONGER_THAN_A_TEST_WAITS;

pub(crate) async fn run_worker_command(
    shared: &Arc<Shared>,
    spec: &WorkerCommandStep,
    context: &StepContext,
) {
    let args = spec
        .args
        .iter()
        .map(|arg| expand_with_vars(shared, arg, context))
        .collect::<Vec<_>>();
    let program = which::which("acpc-worker").unwrap_or_else(|_| "acpc-worker".into());
    let mut command = tokio::process::Command::new(program);
    command
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if spec.stdin.is_some() {
        command.stdin(std::process::Stdio::piped());
    } else {
        command.stdin(std::process::Stdio::null());
    }
    for removal in &spec.remove_env {
        command.env_remove(removal);
    }
    for item in &spec.env {
        command.env(&item.name, expand_with_vars(shared, &item.value, context));
    }
    let spawned = command.spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            shared.violation(format!("acpc-worker spawn failed: {error}"));
            return;
        }
    };
    if let Some(stdin_text) = spec.stdin.as_deref() {
        let expanded = expand_with_vars(shared, stdin_text, context);
        if let Some(mut stdin) = child.stdin.take()
            && stdin.write_all(expanded.as_bytes()).await.is_err()
        {
            shared.violation("acpc-worker stdin write failed");
        }
    }
    let output =
        match tokio::time::timeout(LONGER_THAN_A_TEST_WAITS, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => {
                shared.violation(format!("acpc-worker wait failed: {error}"));
                return;
            }
            Err(_) => {
                shared.violation("acpc-worker command timed out");
                return;
            }
        };
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() != spec.expect_success {
        shared.violation(format!(
            "acpc-worker status mismatch: success={} args={args:?} stdout={stdout} stderr={stderr}",
            output.status.success()
        ));
    }
    if let Some(needle) = spec.expect_stdout_contains.as_deref()
        && !stdout.contains(&expand_with_vars(shared, needle, context))
    {
        shared.violation(format!("acpc-worker stdout missing {needle:?}: {stdout}"));
    }
    if let Some(needle) = spec.expect_stderr_contains.as_deref()
        && !stderr.contains(&expand_with_vars(shared, needle, context))
    {
        shared.violation(format!("acpc-worker stderr missing {needle:?}: {stderr}"));
    }
    if let Some(name) = spec.save_stdout_as.as_deref() {
        crate::fake_acp_steps::store_var(shared, name, serde_json::Value::String(stdout.clone()));
    }
    if !spec.extract.is_empty() {
        match serde_json::from_str::<serde_json::Value>(stdout.trim()) {
            Ok(parsed) => {
                crate::fake_acp_steps::extract_vars(shared, &parsed, &spec.extract, "acpc-worker");
            }
            Err(_) => shared.violation(format!(
                "acpc-worker stdout was not extractable JSON: {stdout}"
            )),
        }
    }
    if let Some(kind) = spec.record_as.as_deref() {
        shared.record(
            kind,
            &json!({
                "args": args,
                "success": output.status.success(),
                "code": output.status.code(),
                "stdout": stdout,
                "stderr": stderr,
            }),
        );
    }
}
