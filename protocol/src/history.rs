use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::SessionEvent;

#[derive(Clone, Serialize, Deserialize)]
pub struct HistoryPage {
    pub version: u32,
    pub logical_session_id: Uuid,
    pub head: i64,
    pub floor: i64,
    pub before: Option<i64>,
    pub state: Vec<SessionEvent>,
    pub events: Vec<SessionEvent>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
}
