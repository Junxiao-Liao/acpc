use super::{
    LocalEventStore, Path, SubagentAssignmentRecord, TEXT_BUDGET_CHARS, Uuid, bounded,
    compact_trace_digest, digest_child_trace, prompts,
};

pub(crate) async fn compile_recovery_context(
    store: &LocalEventStore,
    logical_session_id: &str,
    record: &SubagentAssignmentRecord,
    local_cwd: &Path,
) -> Option<String> {
    let session_id = Uuid::parse_str(logical_session_id).ok()?;
    let events = store
        .child_orchestration_events(&session_id.to_string(), &record.handle)
        .await
        .unwrap_or_default();
    let trace_digest = digest_child_trace(&events, &record.handle).ok()?;
    let (workspace_status, workspace_diff) =
        crate::handoff::workspace_git::snapshot(local_cwd).await;
    let original_task = bounded(&record.task_text, TEXT_BUDGET_CHARS);
    let attempt = record.attempt.to_string();
    let failure_class = record.failure_class.as_deref().unwrap_or("");
    let failure_summary = bounded(
        record.last_summary.as_deref().unwrap_or(""),
        TEXT_BUDGET_CHARS,
    );
    let status_text = bounded(workspace_status.as_deref().unwrap_or(""), TEXT_BUDGET_CHARS);
    let diff_text = bounded(workspace_diff.as_deref().unwrap_or(""), TEXT_BUDGET_CHARS);
    prompts::render(
        "delegation/resume_context.md",
        prompts::RESUME_CONTEXT,
        &[
            ("original_task", original_task.as_str()),
            ("handle", record.handle.as_str()),
            ("failure_class", failure_class),
            ("attempt", attempt.as_str()),
            ("failure_summary", failure_summary.as_str()),
            ("trace_digest", trace_digest.as_str()),
            ("workspace_status", status_text.as_str()),
            ("workspace_diff", diff_text.as_str()),
        ],
    )
    .ok()
}

pub(crate) async fn compile_progress_snapshot(
    store: &LocalEventStore,
    logical_session_id: &str,
    handle: &str,
) -> Option<String> {
    let session_id = Uuid::parse_str(logical_session_id).ok()?;
    let events = store
        .child_orchestration_events(&session_id.to_string(), handle)
        .await
        .ok()?;
    compact_trace_digest(&events, handle)
}

pub(super) fn recovery_line(
    source: &'static str,
    template: &'static str,
    values: &[(&str, &str)],
) -> Option<String> {
    prompts::render(source, template, values)
        .ok()
        .map(|line| line.trim_end().to_owned())
}
