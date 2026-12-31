use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const BOARD_UPDATE: &str = "board_update";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardUpdate {
    pub board: String,
    #[serde(flatten)]
    pub part: BoardPart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum BoardPart {
    Opened,
    Joined { member: String },
    Post(BoardPost),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardPost {
    pub number: u64,
    pub from: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    pub text: String,
    pub posted_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub name: String,
    pub members: Vec<String>,
    pub posts: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardPosts {
    pub members: Vec<String>,
    pub posts: Vec<BoardPost>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedToBoard {
    pub number: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pushed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finished: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

impl BoardUpdate {
    pub fn to_update(&self) -> Value {
        let mut update = json!(self);
        if let Some(fields) = update.as_object_mut() {
            fields.insert("sessionUpdate".to_owned(), json!(BOARD_UPDATE));
        }
        update
    }

    pub fn from_update(update: &Value) -> Option<Self> {
        (update.get("sessionUpdate").and_then(Value::as_str) == Some(BOARD_UPDATE))
            .then(|| Self::deserialize(update).ok())
            .flatten()
    }
}
