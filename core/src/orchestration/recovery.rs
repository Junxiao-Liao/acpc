use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::local_events::subagent_assignments::SubagentAssignmentRecord;
use crate::prompts;

const TRACE_BUDGET_CHARS: usize = 12_000;
const TEXT_BUDGET_CHARS: usize = 4_000;
const COMPACT_SNAPSHOT_CHARS: usize = 1_600;
const COMPACT_TEXT_CHARS: usize = 500;
const MAX_PROMPTS: usize = 4;
const MAX_ASSISTANT_MESSAGES: usize = 3;
const MAX_TOOL_CALLS: usize = 24;
const MAX_LOCATIONS: usize = 24;
const MAX_NOTICES: usize = 4;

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

fn compact_trace_digest(events: &[Event], handle: &str) -> Option<String> {
    let trace = collect_child_trace(events, handle);
    if !trace.has_progress() {
        return None;
    }
    let event_count = trace.event_count.to_string();
    let mut lines = vec![
        recovery_line(
            "delegation/recovery_compact_events.md",
            prompts::RECOVERY_COMPACT_EVENTS,
            &[("event_count", event_count.as_str())],
        )?,
    ];
    if !trace.tool_calls.is_empty() {
        let completed = trace
            .tool_calls
            .values()
            .filter(|tool| matches!(tool.status.as_str(), "completed" | "done" | "success"))
            .count();
        let tool_count = trace.tool_calls.len().to_string();
        let completed_count = completed.to_string();
        lines.push(
            recovery_line(
                "delegation/recovery_compact_tools.md",
                prompts::RECOVERY_COMPACT_TOOLS,
                &[
                    ("tool_count", tool_count.as_str()),
                    ("completed_count", completed_count.as_str()),
                ],
            )?,
        );
        let recent = trace
            .tool_order
            .iter()
            .rev()
            .take(3)
            .rev()
            .filter_map(|id| trace.tool_calls.get(id))
            .map(|tool| format!("{} [{}]", tool.title, tool.status))
            .collect::<Vec<_>>();
        if !recent.is_empty() {
            let tools = recent.join("; ");
            lines.push(
                recovery_line(
                    "delegation/recovery_compact_recent_tools.md",
                    prompts::RECOVERY_COMPACT_RECENT_TOOLS,
                    &[("tools", tools.as_str())],
                )?,
            );
        }
    }
    if let Some(text) = trace.latest_assistant() {
        let text = inline_bounded(text, COMPACT_TEXT_CHARS);
        lines.push(
            recovery_line(
                "delegation/recovery_compact_assistant.md",
                prompts::RECOVERY_COMPACT_ASSISTANT,
                &[("text", text.as_str())],
            )?,
        );
    }
    if !trace.locations.is_empty() {
        let locations = trace
            .locations
            .iter()
            .take(6)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("; ");
        lines.push(
            recovery_line(
                "delegation/recovery_compact_locations.md",
                prompts::RECOVERY_COMPACT_LOCATIONS,
                &[("locations", locations.as_str())],
            )?,
        );
    }
    if let Some(notice) = trace.notices.last() {
        let notice = inline_bounded(notice, 240);
        lines.push(
            recovery_line(
                "delegation/recovery_compact_notice.md",
                prompts::RECOVERY_COMPACT_NOTICE,
                &[("notice", notice.as_str())],
            )?,
        );
    }
    Some(bounded(lines.join("\n").trim_end(), COMPACT_SNAPSHOT_CHARS))
}

fn recovery_line(
    source: &'static str,
    template: &'static str,
    values: &[(&str, &str)],
) -> Option<String> {
    prompts::render(source, template, values)
        .ok()
        .map(|line| line.trim_end().to_owned())
}

fn digest_child_trace(events: &[Event], handle: &str) -> anyhow::Result<String> {
    let trace = collect_child_trace(events, handle);
    let event_count = trace.event_count.to_string();
    let mut output = prompts::render(
        "delegation/recovery_trace_events.md",
        prompts::RECOVERY_TRACE_EVENTS,
        &[("event_count", event_count.as_str())],
    )?
    .trim_end()
    .to_owned();
    if !trace.prompts.is_empty() {
        let items = trace
            .prompts
            .iter()
            .rev()
            .take(MAX_PROMPTS)
            .rev()
            .enumerate()
            .map(|(index, prompt)| format!("{}. {}", index + 1, prompt.trim_end()))
            .collect::<Vec<_>>()
            .join("\n");
        append_recovery_section(
            &mut output,
            "delegation/recovery_prompts_section.md",
            prompts::RECOVERY_PROMPTS_SECTION,
            &items,
        )?;
    }
    let assistant_ids = trace
        .assistant_order
        .iter()
        .rev()
        .take(MAX_ASSISTANT_MESSAGES)
        .rev()
        .collect::<Vec<_>>();
    if !assistant_ids.is_empty() {
        let items = assistant_ids
            .iter()
            .filter_map(|id| trace.assistant_messages.get(*id))
            .map(|text| format!("- {}", bounded(text, TEXT_BUDGET_CHARS).trim_end()))
            .collect::<Vec<_>>()
            .join("\n");
        append_recovery_section(
            &mut output,
            "delegation/recovery_assistant_section.md",
            prompts::RECOVERY_ASSISTANT_SECTION,
            &items,
        )?;
    }
    let tool_ids = trace
        .tool_order
        .iter()
        .rev()
        .take(MAX_TOOL_CALLS)
        .rev()
        .collect::<Vec<_>>();
    if !tool_ids.is_empty() {
        let items = tool_ids
            .iter()
            .filter_map(|id| trace.tool_calls.get(*id))
            .map(|tool| format!("- {} [{}]", tool.title, tool.status))
            .collect::<Vec<_>>()
            .join("\n");
        append_recovery_section(
            &mut output,
            "delegation/recovery_tools_section.md",
            prompts::RECOVERY_TOOLS_SECTION,
            &items,
        )?;
    }
    if !trace.locations.is_empty() {
        let items = trace
            .locations
            .iter()
            .take(MAX_LOCATIONS)
            .map(|location| format!("- {location}"))
            .collect::<Vec<_>>()
            .join("\n");
        append_recovery_section(
            &mut output,
            "delegation/recovery_locations_section.md",
            prompts::RECOVERY_LOCATIONS_SECTION,
            &items,
        )?;
    }
    if !trace.notices.is_empty() {
        let items = trace
            .notices
            .iter()
            .take(MAX_NOTICES)
            .map(|notice| format!("- {notice}"))
            .collect::<Vec<_>>()
            .join("\n");
        append_recovery_section(
            &mut output,
            "delegation/recovery_notices_section.md",
            prompts::RECOVERY_NOTICES_SECTION,
            &items,
        )?;
    }
    Ok(bounded(output.trim_end(), TRACE_BUDGET_CHARS))
}

fn append_recovery_section(
    output: &mut String,
    source: &'static str,
    template: &'static str,
    items: &str,
) -> anyhow::Result<()> {
    let section = prompts::render(source, template, &[("items", items)])?;
    output.push_str("\n\n");
    output.push_str(section.trim_end());
    Ok(())
}

struct TraceDigest {
    event_count: usize,
    prompts: Vec<String>,
    assistant_order: Vec<String>,
    assistant_messages: BTreeMap<String, String>,
    tool_order: Vec<String>,
    tool_calls: BTreeMap<String, ToolTrace>,
    locations: BTreeSet<String>,
    notices: Vec<String>,
}

impl TraceDigest {
    fn has_progress(&self) -> bool {
        self.assistant_messages
            .values()
            .any(|text| !text.trim().is_empty())
            || !self.tool_calls.is_empty()
            || !self.locations.is_empty()
            || !self.notices.is_empty()
    }

    fn latest_assistant(&self) -> Option<&str> {
        self.assistant_order.iter().rev().find_map(|id| {
            self.assistant_messages
                .get(id)
                .map(String::as_str)
                .filter(|text| !text.trim().is_empty())
        })
    }
}

struct ToolTrace {
    title: String,
    status: String,
}

fn collect_child_trace(events: &[Event], handle: &str) -> TraceDigest {
    let mut digest = TraceDigest {
        event_count: 0,
        prompts: Vec::new(),
        assistant_order: Vec::new(),
        assistant_messages: BTreeMap::new(),
        tool_order: Vec::new(),
        tool_calls: BTreeMap::new(),
        locations: BTreeSet::new(),
        notices: Vec::new(),
    };
    for event in events {
        let Event::OrchestrationUpdate { session_id, update } = event else {
            continue;
        };
        if !child_update_applies(session_id, update, handle) {
            continue;
        }
        digest.event_count += 1;
        match update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("")
        {
            "session_message" => {
                if let Some(text) = update_text(update) {
                    if update.get("recipientSessionId").and_then(Value::as_str) == Some(handle) {
                        digest.prompts.push(bounded(&text, TEXT_BUDGET_CHARS));
                    } else if update.get("senderSessionId").and_then(Value::as_str)
                        == Some(handle)
                    {
                        append_assistant_message(
                            &mut digest.assistant_order,
                            &mut digest.assistant_messages,
                            update,
                            &text,
                            "child-report",
                            true,
                        );
                    }
                }
            }
            "agent_message" | "agent_message_chunk" => {
                if let Some(text) = update_text(update) {
                    append_assistant_message(
                        &mut digest.assistant_order,
                        &mut digest.assistant_messages,
                        update,
                        &text,
                        "assistant",
                        update.get("sessionUpdate").and_then(Value::as_str)
                            == Some("agent_message"),
                    );
                }
            }
            "tool_call" | "tool_call_update" => {
                let title = update
                    .get("title")
                    .or_else(|| update.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_owned();
                let id = update
                    .get("toolCallId")
                    .or_else(|| update.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or(title.as_str())
                    .to_owned();
                if !digest.tool_calls.contains_key(&id) {
                    digest.tool_order.push(id.clone());
                }
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("running")
                    .to_owned();
                let entry = digest.tool_calls.entry(id).or_insert_with(|| ToolTrace {
                    title: title.clone(),
                    status: status.clone(),
                });
                entry.title = title;
                entry.status = status;
                collect_locations(update, &mut digest.locations, 0);
            }
            "notice" | "session_notice" => {
                if let Some(text) = notice_text(update)
                    && !digest
                        .notices
                        .iter()
                        .any(|existing| existing.as_str() == text.as_str())
                {
                    digest.notices.push(bounded(&text, 240));
                }
            }
            _ => {}
        }
    }
    digest
}

fn append_assistant_message(
    order: &mut Vec<String>,
    messages: &mut BTreeMap<String, String>,
    update: &Value,
    text: &str,
    fallback_id: &str,
    replace: bool,
) {
    let id = update
        .get("messageId")
        .and_then(Value::as_str)
        .unwrap_or(fallback_id)
        .to_owned();
    if !messages.contains_key(&id) {
        order.push(id.clone());
    }
    let message = messages.entry(id).or_default();
    if replace {
        message.clear();
    }
    message.push_str(text);
}

fn child_update_applies(session_id: &str, update: &Value, handle: &str) -> bool {
    session_id == handle
        || update.get("sessionId").and_then(Value::as_str) == Some(handle)
        || update.get("senderSessionId").and_then(Value::as_str) == Some(handle)
        || update.get("recipientSessionId").and_then(Value::as_str) == Some(handle)
}

fn update_text(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    content.as_array().and_then(|items| {
        items.iter().find_map(|item| {
            if let Some(text) = item.as_str() {
                return Some(text.to_owned());
            }
            item.get("text").and_then(Value::as_str).map(str::to_owned)
        })
    })
}

fn notice_text(update: &Value) -> Option<String> {
    let title = update
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let message = update
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let description = update
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let primary = if title.is_empty() { message } else { title };
    if primary.is_empty() {
        return None;
    }
    if description.is_empty() || primary == description {
        Some(primary.to_owned())
    } else {
        Some(format!("{primary} — {description}"))
    }
}

fn collect_locations(value: &Value, locations: &mut BTreeSet<String>, depth: usize) {
    if depth > 4 || locations.len() >= MAX_LOCATIONS * 2 {
        return;
    }
    match value {
        Value::Object(object) => {
            for (key, item) in object {
                if matches!(
                    key.as_str(),
                    "path" | "file_path" | "filePath" | "cwd" | "command" | "cmd"
                ) && let Some(text) = item.as_str()
                {
                    let text = text.trim();
                    if !text.is_empty() {
                        locations.insert(bounded(text, 240));
                    }
                }
                collect_locations(item, locations, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_locations(item, locations, depth + 1);
            }
        }
        _ => {}
    }
}

fn inline_bounded(text: &str, limit: usize) -> String {
    bounded(&text.split_whitespace().collect::<Vec<_>>().join(" "), limit)
}

fn bounded(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}
