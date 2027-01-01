pub(crate) mod boards;
pub(crate) mod concurrency;
pub(crate) mod control;
mod join;
mod lifecycle;
pub(crate) mod policy;
pub(crate) mod projection;
pub(crate) mod strings;
mod transport;

pub(crate) use join::{answer, compaction, driver, operations, review_escalation, root_turn};
pub use lifecycle::agents_elsewhere::{AgentsElsewhere, DIRECTORY_ELSEWHERE, OpensAgents};
pub(crate) use lifecycle::agents_elsewhere::{open_elsewhere, registry_elsewhere};
pub(crate) use lifecycle::{assignment, child, delegated, recovery, temp_artifacts};
pub(crate) use policy::{permission, redaction, shell_syntax};
pub use projection::messages;
pub(crate) use projection::{
    answer_text, message_content, session_brief, stream_filter, tool_call, tool_copy, usage_rollup,
    usage_update, worker_names,
};
pub(crate) use transport::{
    fallback, ipc_bridge, ipc_shim, mcp_http, mcp_http_policy, mcp_messages, tool_definitions,
};

pub(crate) use answer::redact_update;
pub use boards::{SWARM_COMMAND, is_swarm_command, swarm_task};
pub use control::{SessionDelegation, WorkerInvocation};
pub use delegated::open_lead_connection;
pub(crate) use delegated::{
    describe_subagent_server, describe_subagent_tools, invoke_subagent_once,
};
pub use driver::{
    OrchestrationConfig, OrchestrationSession, TurnRequest, consumer_subscription_warning,
    orchestrate_turn,
};
#[cfg(unix)]
pub(crate) use lifecycle::temp_artifacts::new_cpu_profile_directory;
pub use lifecycle::temp_artifacts::remove_leftover_directories_in_background;
pub use projection::answer_text::{AnswerCollector, OMISSION_MARKER};
pub use projection::events::OrchestrationUpdate;
