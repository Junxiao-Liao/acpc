use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionEvent {
    pub logical_session_id: Uuid,
    pub seq: i64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    SessionCreated,
    HarnessBound {
        harness_id: String,
        native_session_id: String,
    },
    PromptSubmitted {
        text: String,
    },
    AgentUpdate {
        update: Value,
    },
    PromptFinished,
    PromptFailed,
}
