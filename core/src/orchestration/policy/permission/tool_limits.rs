use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acpc_protocol::orchestration::{FailureKind, ToolRights, ToolUse, mcp_tool_name};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::evaluate::{mcp_tool_extraction, tool_command_text};
use super::reroute::{mcp_prefixed_parts, server_strings, tool_name_strings};
use crate::failure::Failure;
use crate::prompts;

const TIME_TO_ASK: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeniedCall {
    ShouldAsk,
    Refused,
    Over,
}

pub(crate) struct ToolLimits {
    pub rights: ToolRights,
    denied_calls: Mutex<BTreeMap<String, DeniedCall>>,
    broken_by: watch::Sender<Option<String>>,
    was_warned: AtomicBool,
}

impl ToolLimits {
    pub(crate) fn new(rights: ToolRights) -> Arc<Self> {
        Arc::new(Self {
            rights,
            denied_calls: Mutex::default(),
            broken_by: watch::Sender::new(None),
            was_warned: AtomicBool::new(false),
        })
    }

    pub(crate) fn reason_to_refuse(&self, params: &Value) -> Option<String> {
        let tool = requested_tool(params);
        if self.rights.permit(&tool) {
            return None;
        }
        self.note_refusal(requested_call_id(params));
        Some(explanation(tool.name()))
    }

    pub(crate) fn follow_call(self: &Arc<Self>, tool_call: &Value) {
        let Some(id) = tool_call.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let status = tool_call.get("status").and_then(Value::as_str);
        let tool = tool_use(tool_call, &Value::Null);
        if self.rights.permit(&tool) {
            return;
        }
        let known = self.calls().get(id).copied();
        match (status, known) {
            (Some("completed"), None | Some(DeniedCall::ShouldAsk)) => {
                self.calls().insert(id.to_owned(), DeniedCall::Over);
                self.broken_by(&tool);
            }
            (Some("completed" | "failed" | "cancelled"), _) => {
                self.calls().insert(id.to_owned(), DeniedCall::Over);
            }
            (Some("in_progress"), None) => {
                self.calls().insert(id.to_owned(), DeniedCall::ShouldAsk);
                self.expect_question(id.to_owned(), tool);
            }
            _ => {}
        }
    }

    pub(crate) async fn until_broken(&self) {
        let _ = self.broken_by.subscribe().wait_for(Option::is_some).await;
    }

    pub(crate) fn warn_or_end(&self) -> anyhow::Result<String> {
        let tool = self.broken_by.send_replace(None).unwrap_or_default();
        self.calls()
            .values_mut()
            .for_each(|call| *call = DeniedCall::Over);
        if !self.was_warned.swap(true, Ordering::Relaxed) {
            return Ok(explanation(&tool));
        }
        let report = prompts::render(
            "delegation/denied_tool_ran.md",
            prompts::DENIED_TOOL_RAN,
            &[("tool", &tool)],
        )?;
        Err(Failure::error(FailureKind::Failed, report.trim_end()))
    }

    pub(crate) fn brief(&self) -> anyhow::Result<String> {
        let allowed = self.rights.allowed.as_ref().map(|tools| {
            let tools: Vec<&str> = tools.iter().map(String::as_str).collect();
            prompts::render(
                "delegation/tool_limits_allowed.md",
                prompts::TOOL_LIMITS_ALLOWED,
                &[("tools", &tools.join(", "))],
            )
        });
        let denied = (!self.rights.denied.is_empty()).then(|| {
            let tools: Vec<&str> = self.rights.denied.iter().map(String::as_str).collect();
            prompts::render(
                "delegation/tool_limits_denied.md",
                prompts::TOOL_LIMITS_DENIED,
                &[("tools", &tools.join(", "))],
            )
        });
        let limits: Vec<String> = allowed
            .into_iter()
            .chain(denied)
            .collect::<anyhow::Result<_>>()?;
        prompts::render(
            "delegation/tool_limits.md",
            prompts::TOOL_LIMITS,
            &[("limits", limits.concat().trim_end())],
        )
    }

    fn expect_question(self: &Arc<Self>, id: String, tool: ToolUse) {
        let limits = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(TIME_TO_ASK).await;
            let unasked = limits.calls().get(&id) == Some(&DeniedCall::ShouldAsk);
            if unasked {
                limits.broken_by(&tool);
            }
        });
    }

    fn note_refusal(&self, call_id: Option<&str>) {
        let mut calls = self.calls();
        match call_id {
            Some(id) => {
                calls.insert(id.to_owned(), DeniedCall::Refused);
            }
            None => calls
                .values_mut()
                .filter(|call| **call == DeniedCall::ShouldAsk)
                .for_each(|call| *call = DeniedCall::Refused),
        }
    }

    fn broken_by(&self, tool: &ToolUse) {
        self.broken_by.send_replace(Some(tool.name().to_owned()));
    }

    fn calls(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, DeniedCall>> {
        self.denied_calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn explanation(tool: &str) -> String {
    prompts::render(
        "delegation/denied_tool.md",
        prompts::DENIED_TOOL,
        &[("tool", tool)],
    )
    .map_or_else(
        |error| format!("{error:#}"),
        |reason| reason.trim_end().to_owned(),
    )
}

fn requested_call_id(params: &Value) -> Option<&str> {
    [
        "/toolCall/toolCallId",
        "/subject/toolCall/toolCallId",
        "/subject/toolCallId",
    ]
    .into_iter()
    .find_map(|place| params.pointer(place).and_then(Value::as_str))
}

pub(crate) fn requested_tool(params: &Value) -> ToolUse {
    let subject = params.get("subject").unwrap_or(&Value::Null);
    if subject.get("type").and_then(Value::as_str) == Some("command") {
        return built_in("execute");
    }
    let tool_call = params
        .get("toolCall")
        .or_else(|| subject.get("toolCall"))
        .unwrap_or(subject);
    tool_use(tool_call, params)
}

fn tool_use(tool_call: &Value, params: &Value) -> ToolUse {
    let has_command = tool_command_text(tool_call).is_some();
    let kind = match tool_call.get("kind").and_then(Value::as_str) {
        None | Some("other") if has_command => "execute".to_owned(),
        None => "other".to_owned(),
        Some(kind) => plain_kind(&kind.to_ascii_lowercase()).to_owned(),
    };
    if let Some(name) = name_from_the_harness(tool_call) {
        return ToolUse {
            mcp_tool: Some(name),
            ..built_in(&kind)
        };
    }
    let mcp_tool = name_in_the_arguments(tool_call, params);
    let looks_built_in = has_command || matches!(kind.as_str(), "edit" | "delete" | "move");
    ToolUse {
        kind_counts_too: mcp_tool.is_some() && looks_built_in,
        mcp_tool,
        kind,
    }
}

fn built_in(kind: &str) -> ToolUse {
    ToolUse {
        kind: kind.to_owned(),
        mcp_tool: None,
        kind_counts_too: false,
    }
}

fn plain_kind(kind: &str) -> &str {
    match kind {
        "write" | "create" | "patch" | "apply_patch" => "edit",
        "shell" | "bash" | "terminal" | "command" => "execute",
        "read" | "search" | "fetch" | "edit" | "delete" | "move" | "execute" | "think"
        | "switch_mode" => kind,
        _ => "other",
    }
}

fn name_from_the_harness(tool_call: &Value) -> Option<String> {
    let name = tool_call.get("name").and_then(Value::as_str);
    let in_details = tool_call
        .get("_meta")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|details| details.values())
        .flat_map(|detail| {
            let inner = detail.as_object().into_iter().flat_map(|map| map.values());
            std::iter::once(detail).chain(inner)
        })
        .filter_map(Value::as_str);
    name.into_iter().chain(in_details).find_map(prefixed_name)
}

fn name_in_the_arguments(tool_call: &Value, params: &Value) -> Option<String> {
    let title = tool_call.get("title").and_then(Value::as_str);
    let first_word = title.and_then(|title| title.split_whitespace().next());
    let names = tool_name_strings(tool_call, params);
    names
        .iter()
        .map(String::as_str)
        .chain(first_word)
        .find_map(prefixed_name)
        .or_else(|| {
            let server = server_strings(tool_call, params).into_iter().next()?;
            let tool = tool_call
                .pointer("/rawInput/tool")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| mcp_tool_extraction(tool_call, params));
            Some(mcp_tool_name(&server, tool.as_deref()))
        })
}

fn prefixed_name(name: &str) -> Option<String> {
    let (server, tool) = mcp_prefixed_parts(name)?;
    Some(mcp_tool_name(&server, Some(&tool)))
}

pub(crate) fn as_request(tool_call: &Value) -> Value {
    json!({ "toolCall": tool_call })
}
