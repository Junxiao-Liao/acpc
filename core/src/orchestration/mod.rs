pub(crate) mod control;
mod join;
mod lifecycle;
pub(crate) mod policy;
mod projection;
pub(crate) mod strings;
mod transport;

pub(crate) use join::{answer, driver, operations, review_escalation, root_turn};
pub(crate) use lifecycle::{assignment, child, delegated, recovery, temp_artifacts};
pub(crate) use policy::{permission, redaction, shell_syntax};
pub use projection::messages;
pub(crate) use projection::{
    message_content, session_brief, stream_filter, tool_call, tool_copy, usage_rollup,
    usage_update, worker_names,
};
pub(crate) use transport::{
    fallback, ipc_bridge, ipc_shim, mcp_bridge, mcp_http as mcp_http_transport, mcp_http_policy,
};

pub use answer::AnswerCollector;
pub(crate) use answer::redact_update;
pub use control::{SessionDelegation, WorkerInvocation};
pub use delegated::{invoke_subagent_once, open_delegated_connection};
pub use driver::{
    MAX_TURN_EVENTS, OrchestrationConfig, OrchestrationSession, TurnRequest,
    consumer_subscription_warning, orchestrate_turn,
};
pub use lifecycle::temp_artifacts::remove_leftover_directories_in_background;
pub use mcp_bridge::{
    MCP_PROTOCOL_VERSIONS, subagent_server_instructions, subagent_tool_definitions,
};
pub use policy::roles::OrchestrationTier;
pub use projection::events::OrchestrationUpdate;
pub use tool_call::{SubagentToolCall, subagent_tool_call};
