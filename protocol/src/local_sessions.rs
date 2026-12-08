use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LocalSessionSummary {
    pub id: Uuid,
    pub cwd: String,
    pub created_at_ms: i64,
}
