use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FakeVersion {
    #[default]
    V1,
    V2,
}

impl FakeVersion {
    pub fn number(self) -> u64 {
        match self {
            Self::V1 => 1,
            Self::V2 => 2,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FakeCapabilities {
    pub list: bool,
    pub load: bool,
    pub system_prompt: bool,
    pub additional_directories: bool,
    pub mcp_http: bool,
    pub mcp_stdio: bool,
    pub mcp_capabilities_null: bool,
    pub mid_turn_steer: bool,
    pub mid_turn_prompts: bool,
    pub no_native_delegation_switch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FakeModelSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FakeOptionSpec {
    pub value: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FakeControlSpec {
    pub models: Vec<FakeModelSpec>,
    pub takes_unlisted_models: bool,
    pub effort_options: Vec<FakeOptionSpec>,
    pub model_effort_options: BTreeMap<String, Vec<FakeOptionSpec>>,
    pub current_model: String,
    pub current_effort: String,
    pub available_commands: Vec<Value>,
    pub announce_commands_after_ms: Option<u64>,
    pub modes: Vec<FakeOptionSpec>,
    pub current_mode: String,
    pub mode_change_waits_for: Option<String>,
    pub booleans: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvExpectation {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpcErrorSpec {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeSessionSpec {
    pub session_id: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListPage {
    pub expect_cursor: Option<String>,
    pub sessions: Vec<NativeSessionSpec>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AttachScript {
    pub expect_session_id: Option<String>,
    pub forbid_replay_from: bool,
    pub expect_replay_from: Option<Value>,
    pub require_file: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CancelConfig {
    pub count_file: Option<String>,
    pub validate_notification: bool,
    pub validate_session_params: bool,
    pub expect_prompt_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SteerConfig {
    pub accept: bool,
    pub count_file: Option<String>,
    pub texts_file: Option<String>,
    pub validate_session_params: bool,
    pub response_delay_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PromptScript {
    pub expect_text: Option<String>,
    pub ack: Option<bool>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostSpec {
    pub amount: f64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionOptionSpec {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

impl Default for PermissionOptionSpec {
    fn default() -> Self {
        Self {
            option_id: "once".into(),
            name: "Allow once".into(),
            kind: "allow_once".into(),
        }
    }
}

pub fn standard_permission_options() -> Vec<PermissionOptionSpec> {
    vec![
        PermissionOptionSpec::default(),
        PermissionOptionSpec {
            option_id: "global".into(),
            name: "Allow always".into(),
            kind: "allow_always".into(),
        },
        PermissionOptionSpec {
            option_id: "deny".into(),
            name: "Deny".into(),
            kind: "reject_once".into(),
        },
    ]
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PermissionStep {
    pub id: String,
    pub title: String,
    pub bare: bool,
    pub no_wait: bool,
    pub command: Option<String>,
    pub tool_call: Option<Value>,
    pub subject: Option<Value>,
    pub options: Vec<PermissionOptionSpec>,
    pub expect_outcome: Option<String>,
    pub expect_option_id: Option<String>,
    pub expect_error_code: Option<i64>,
    pub expect_reason_contains: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ElicitStep {
    pub id: String,
    pub mode: String,
    pub message: String,
    pub requested_schema: Option<Value>,
    pub url: Option<String>,
    pub elicitation_id: Option<String>,
    pub expect_error_code: Option<i64>,
    pub expect_action: Option<String>,
    pub expect_content: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VarExtraction {
    pub pointer: String,
    pub save_as: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpCallStep {
    pub tool: String,
    pub arguments: Value,
    pub server_index: usize,
    pub save_text_as: Option<String>,
    pub extract: Vec<VarExtraction>,
    pub record_as: Option<String>,
    pub expect_error: bool,
    pub thinking_ms: u64,
}

impl Default for McpCallStep {
    fn default() -> Self {
        Self {
            tool: String::new(),
            arguments: Value::Null,
            server_index: 0,
            save_text_as: None,
            extract: Vec::new(),
            record_as: None,
            expect_error: false,
            thinking_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpRequestStep {
    pub method: String,
    pub params: Value,
    pub server_index: usize,
    pub save_response_as: Option<String>,
    pub record_as: Option<String>,
    pub expect_error: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExtractPromptStep {
    pub pointer: String,
    pub save_as: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpHeaderSpec {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpHttpProbeStep {
    pub server_index: usize,
    pub method: String,
    pub path: String,
    pub headers: Vec<HttpHeaderSpec>,
    pub body: Option<String>,
    pub use_config_auth: bool,
    pub content_type: bool,
    pub content_length: bool,
    pub chunked: bool,
    pub expect_status: u16,
    pub expect_body_contains: Option<String>,
    pub record_as: Option<String>,
}

impl Default for McpHttpProbeStep {
    fn default() -> Self {
        Self {
            server_index: 0,
            method: "POST".into(),
            path: "/mcp".into(),
            headers: Vec::new(),
            body: None,
            use_config_auth: true,
            content_type: true,
            content_length: true,
            chunked: false,
            expect_status: 200,
            expect_body_contains: None,
            record_as: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkerCommandStep {
    pub args: Vec<String>,
    pub stdin: Option<String>,
    pub env: Vec<EnvExpectation>,
    pub remove_env: Vec<String>,
    pub expect_success: bool,
    pub expect_stdout_contains: Option<String>,
    pub expect_stderr_contains: Option<String>,
    pub extract: Vec<VarExtraction>,
    pub save_stdout_as: Option<String>,
    pub record_as: Option<String>,
}

impl Default for WorkerCommandStep {
    fn default() -> Self {
        Self {
            args: Vec::new(),
            stdin: None,
            env: Vec::new(),
            remove_env: Vec::new(),
            expect_success: true,
            expect_stdout_contains: None,
            expect_stderr_contains: None,
            extract: Vec::new(),
            save_stdout_as: None,
            record_as: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    State {
        state: String,
        #[serde(default)]
        stop_reason: Option<String>,
    },
    Text {
        text: String,
    },
    Chunks {
        pieces: Vec<String>,
        #[serde(default)]
        message_id: Option<String>,
    },
    Snapshot {
        message_id: String,
        content: Vec<Value>,
    },
    Usage {
        used: u64,
        size: u64,
        #[serde(default)]
        cost: Option<CostSpec>,
    },
    Update {
        update: Value,
    },
    Notice {
        severity: String,
        title: String,
        #[serde(default)]
        description: Option<String>,
    },
    Permission(PermissionStep),
    Elicit(ElicitStep),
    McpCall(McpCallStep),
    McpRequest(McpRequestStep),
    McpHttpProbe(McpHttpProbeStep),
    AllowReviews,
    GoOnWhenEveryAgentReported,
    WorkerCommand(WorkerCommandStep),
    ExtractPrompt(ExtractPromptStep),
    ExpectPromptContains {
        text: String,
    },
    WriteFile {
        path: String,
        content: String,
    },
    ExitIfFileMissing {
        path: String,
        code: i32,
    },
    WaitFile {
        path: String,
        timeout_ms: Option<u64>,
    },
    WaitUntilStored {
        database: String,
        number_query: String,
    },
    TextUntilFile {
        text: String,
        path: String,
    },
    WaitCancel,
    WaitSteer {
        count: Option<usize>,
    },
    Stderr {
        text: String,
    },
    Delay {
        ms: u64,
    },
    Finish {
        #[serde(default)]
        stop_reason: Option<String>,
    },
    Refuse(RpcErrorSpec),
    RefuseIfFileMissing {
        path: String,
        error: RpcErrorSpec,
    },
    Record {
        kind: String,
        #[serde(default)]
        data: Value,
    },
    StdoutLine {
        text: String,
    },
    LargeUpdate {
        megabytes: usize,
    },
    Exit {
        code: i32,
    },
    CloseStdout,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scenario {
    pub version: FakeVersion,
    pub agent_name: String,
    pub capabilities: FakeCapabilities,
    pub session_id: String,
    pub expect_env: Vec<EnvExpectation>,
    pub pid_file: Option<String>,
    pub log_file: Option<String>,
    pub records_file: Option<String>,
    pub validate_initialize_hybrid: bool,
    pub expect_elicitation_capability: Option<bool>,
    pub reject_unmatched_responses: bool,
    pub validate_cwd_absolute: bool,
    pub expect_plain_mcp_boundary: bool,
    pub expect_delegation_env: Option<bool>,
    pub record_session_params: bool,
    pub record_config_options: bool,
    pub record_prompts: bool,
    pub record_environment: bool,
    pub record_launch_env: Option<Vec<String>>,
    pub refuse_argument: Option<String>,
    pub forbid_session_new: bool,
    pub forbid_new_when_file: Option<String>,
    pub validate_prompt_shape: bool,
    pub prompt_at_most_once: bool,
    pub validate_turn_serial: bool,
    pub open_delay_ms: u64,
    pub startup: Vec<Step>,
    pub session_new_error: Option<RpcErrorSpec>,
    pub session_new_gate: Option<std::net::SocketAddr>,
    pub emit_session_new_idle: bool,
    pub prompt_error: Option<RpcErrorSpec>,
    pub session_new_stderr: Vec<String>,
    pub list_pages: Vec<ListPage>,
    pub attach: Option<AttachScript>,
    pub prompts: Vec<PromptScript>,
    pub repeat_last_prompt: bool,
    pub prompts_by_task: BTreeMap<String, Vec<PromptScript>>,
    pub cancel: CancelConfig,
    pub steer: SteerConfig,
    pub controls: FakeControlSpec,
    pub prompt_count_file: Option<String>,
    pub save_on_stop: Option<SaveOnStop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveOnStop {
    pub file: String,
    pub save_ms: u64,
    pub needs_termination_signal: bool,
    pub only_after_file: Option<String>,
}

impl Default for Scenario {
    fn default() -> Self {
        Scenario {
            version: FakeVersion::V1,
            agent_name: "fake".into(),
            capabilities: FakeCapabilities::default(),
            session_id: "fake-session".into(),
            expect_env: Vec::new(),
            pid_file: None,
            log_file: None,
            records_file: None,
            validate_initialize_hybrid: false,
            expect_elicitation_capability: None,
            reject_unmatched_responses: false,
            validate_cwd_absolute: true,
            expect_plain_mcp_boundary: false,
            expect_delegation_env: None,
            record_session_params: false,
            record_config_options: false,
            record_prompts: false,
            record_environment: false,
            record_launch_env: None,
            refuse_argument: None,
            forbid_session_new: false,
            forbid_new_when_file: None,
            validate_prompt_shape: false,
            prompt_at_most_once: false,
            validate_turn_serial: false,
            open_delay_ms: 0,
            startup: Vec::new(),
            session_new_error: None,
            session_new_gate: None,
            emit_session_new_idle: true,
            prompt_error: None,
            session_new_stderr: Vec::new(),
            list_pages: Vec::new(),
            attach: None,
            prompts: Vec::new(),
            repeat_last_prompt: false,
            prompts_by_task: BTreeMap::new(),
            cancel: CancelConfig::default(),
            steer: SteerConfig::default(),
            controls: FakeControlSpec::default(),
            prompt_count_file: None,
            save_on_stop: None,
        }
    }
}

impl Scenario {
    pub fn v1() -> Self {
        Self::default()
    }

    pub fn v2() -> Self {
        Scenario {
            version: FakeVersion::V2,
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.agent_name = name.into();
        self
    }

    pub fn session(mut self, session_id: &str) -> Self {
        self.session_id = session_id.into();
        self
    }

    pub fn log(mut self, path: &std::path::Path) -> Self {
        self.log_file = Some(path.display().to_string());
        self
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

pub fn finish() -> Step {
    Step::Finish { stop_reason: None }
}

pub fn text(value: impl Into<String>) -> Step {
    Step::Text { text: value.into() }
}

pub fn state(value: &str) -> Step {
    Step::State {
        state: value.into(),
        stop_reason: None,
    }
}
