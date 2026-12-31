use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::approvals::PermissionDecision;
use crate::capabilities::SessionControls;
use crate::elicitation::FormDecision;
use crate::events::SessionEvent;
use crate::orchestration::ResearchRequest;

pub const DEEP_RESEARCH_CAPABILITY: &str = "deep_research";
pub const SWARM_CAPABILITY: &str = "swarm";

pub const BRIDGE_REGISTRATION_BYTES: usize = 512 * 1024;
pub const BRIDGE_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

const fn registration_bytes() -> usize {
    BRIDGE_REGISTRATION_BYTES
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteWorkOrigin {
    Local,
    Hosted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteWorkSummary {
    pub id: Uuid,
    pub title: String,
    pub harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    pub cwd: String,
    pub origin: RemoteWorkOrigin,
    pub active: bool,
    #[serde(default)]
    pub working: bool,
    pub created_at_ms: i64,
    #[serde(default)]
    pub last_activity_ms: i64,
    #[serde(default)]
    pub controls: SessionControls,
    #[serde(default)]
    pub bridge_capabilities: Vec<String>,
}

impl RemoteWorkSummary {
    pub fn offers(&self, capability: &str) -> bool {
        self.bridge_capabilities
            .iter()
            .any(|offered| offered == capability)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeClientMessage {
    Register {
        id: Uuid,
        title: String,
        harness: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        computer: Option<String>,
        cwd: String,
        #[serde(default)]
        controls: SessionControls,
        #[serde(default)]
        capabilities: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        head: Option<i64>,
    },
    Event {
        event: SessionEvent,
    },
    Controls {
        controls: SessionControls,
    },
    Response {
        request_id: Uuid,
        ok: bool,
        #[serde(default)]
        payload: Value,
    },
    Heartbeat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeServerMessage {
    Registered {
        work_id: Uuid,
        #[serde(default)]
        resume_seq: i64,
        #[serde(default = "registration_bytes")]
        max_message_bytes: usize,
    },
    SubmitPrompt {
        request_id: Uuid,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        research: Option<ResearchRequest>,
    },
    CancelTurn {
        request_id: Uuid,
        turn_id: Uuid,
    },
    ResolvePermission {
        request_id: Uuid,
        decision_id: Uuid,
        decision: PermissionDecision,
    },
    ResolveForm {
        request_id: Uuid,
        decision_id: Uuid,
        decision: FormDecision,
    },
    GetForm {
        request_id: Uuid,
        decision_id: Uuid,
    },
    SwitchHarness {
        request_id: Uuid,
        harness: String,
    },
    SetModel {
        request_id: Uuid,
        model_id: String,
        #[serde(default)]
        tier: Option<String>,
    },
    SetThoughtLevel {
        request_id: Uuid,
        thought_level: String,
        #[serde(default)]
        tier: Option<String>,
    },
    SetMode {
        request_id: Uuid,
        mode_id: String,
    },
    SearchFiles {
        request_id: Uuid,
        q: String,
        limit: usize,
    },
    ListBoards {
        request_id: Uuid,
    },
    ReadBoard {
        request_id: Uuid,
        board: String,
        #[serde(default)]
        after: u64,
    },
    PostToBoard {
        request_id: Uuid,
        board: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        to: Vec<String>,
    },
    Close,
}
