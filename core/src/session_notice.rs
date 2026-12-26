use serde_json::{Value, json};

pub(crate) fn session_notice(message: impl Into<String>) -> Value {
    json!({"sessionUpdate": "session_notice", "message": message.into()})
}
