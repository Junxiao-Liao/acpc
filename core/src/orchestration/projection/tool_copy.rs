use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub(crate) struct ToolCopy {
    pub server: Option<ServerCopy>,
    pub tool: ToolDescription,
    pub params: BTreeMap<String, ParameterDescription>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ServerCopy {
    pub instructions: String,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ToolDescription {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ParameterDescription {
    pub description: String,
}

pub(crate) struct DelegationToolCopy {
    pub delegate: ToolCopy,
    pub message: ToolCopy,
    pub resolve_review: ToolCopy,
    pub cancel: ToolCopy,
}

pub(crate) fn delegation_tool_copy() -> anyhow::Result<DelegationToolCopy> {
    Ok(DelegationToolCopy {
        delegate: delegate_copy()?,
        message: message_copy()?,
        resolve_review: resolve_copy()?,
        cancel: cancel_copy()?,
    })
}

fn delegate_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/delegate.toml",
        include_str!("../../../prompts/tools/delegate.toml"),
        "delegate",
        &[
            "label",
            "task",
            "tasks",
            "candidate",
            "resume_handle",
            "timeout_secs",
            "allowed_tools",
            "denied_tools",
            "board",
            "board_of_task",
        ],
        true,
    )
}

fn message_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/message_subagent.toml",
        include_str!("../../../prompts/tools/message_subagent.toml"),
        "message_subagent",
        &["handle", "message"],
        false,
    )
}

fn resolve_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/resolve_subagent_review.toml",
        include_str!("../../../prompts/tools/resolve_subagent_review.toml"),
        "resolve_subagent_review",
        &["ticket", "response", "decision", "content"],
        false,
    )
}

fn cancel_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/cancel_subagent.toml",
        include_str!("../../../prompts/tools/cancel_subagent.toml"),
        "cancel_subagent",
        &["handle"],
        false,
    )
}

pub(crate) fn set_plan_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/set_plan.toml",
        include_str!("../../../prompts/tools/set_plan.toml"),
        "set_plan",
        &["questions", "text", "state"],
        false,
    )
}

pub(crate) fn save_passage_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/save_passage.toml",
        include_str!("../../../prompts/tools/save_passage.toml"),
        "save_passage",
        &["url", "title", "excerpt"],
        true,
    )
}

pub(crate) fn publish_report_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/publish_report.toml",
        include_str!("../../../prompts/tools/publish_report.toml"),
        "publish_report",
        &["title", "body", "no_web_access"],
        false,
    )
}

pub(crate) fn post_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/post.toml",
        include_str!("../../../prompts/tools/post.toml"),
        "post",
        &["text", "to"],
        true,
    )
}

pub(crate) fn read_board_copy() -> anyhow::Result<ToolCopy> {
    static COPY: OnceLock<Result<ToolCopy, String>> = OnceLock::new();
    load_copy(
        &COPY,
        "tools/read_board.toml",
        include_str!("../../../prompts/tools/read_board.toml"),
        "read_board",
        &["after"],
        false,
    )
}

pub(crate) fn server_instructions(copy: ToolCopy) -> anyhow::Result<String> {
    let name = copy.tool.name;
    copy.server
        .map(|server| server.instructions)
        .ok_or_else(|| anyhow::anyhow!("{name} tool definition is missing server instructions"))
}

fn load_copy(
    cell: &OnceLock<Result<ToolCopy, String>>,
    source: &'static str,
    text: &'static str,
    expected_name: &'static str,
    expected_params: &[&'static str],
    server_required: bool,
) -> anyhow::Result<ToolCopy> {
    cell.get_or_init(|| {
        validate_copy(
            source,
            text,
            expected_name,
            expected_params,
            server_required,
        )
    })
    .clone()
    .map_err(anyhow::Error::msg)
}

fn validate_copy(
    source: &'static str,
    text: &'static str,
    expected_name: &'static str,
    expected_params: &[&'static str],
    server_required: bool,
) -> Result<ToolCopy, String> {
    let copy = toml::from_str::<ToolCopy>(text)
        .map_err(|error| format!("prompt tool definition {source} is invalid TOML: {error}"))?;
    if copy.tool.name != expected_name {
        return Err(format!(
            "prompt tool definition {source} has tool name '{}' instead of '{expected_name}'",
            copy.tool.name
        ));
    }
    if copy.tool.description.trim().is_empty() {
        return Err(format!(
            "prompt tool definition {source} has an empty description"
        ));
    }
    let actual = copy.params.keys().map(String::as_str).collect::<Vec<_>>();
    let mut expected_sorted = expected_params.to_vec();
    expected_sorted.sort_unstable();
    if actual != expected_sorted {
        return Err(format!(
            "prompt tool definition {source} parameters are {:?}, expected {:?}",
            actual, expected_sorted
        ));
    }
    for (name, parameter) in &copy.params {
        if parameter.description.trim().is_empty() {
            return Err(format!(
                "prompt tool definition {source} has an empty description for parameter '{name}'"
            ));
        }
    }
    if server_required
        && copy
            .server
            .as_ref()
            .is_none_or(|server| server.instructions.trim().is_empty())
    {
        return Err(format!(
            "prompt tool definition {source} is missing server instructions"
        ));
    }
    if !server_required && copy.server.is_some() {
        return Err(format!(
            "prompt tool definition {source} must not duplicate server instructions"
        ));
    }
    Ok(copy)
}
