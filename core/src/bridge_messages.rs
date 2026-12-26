use acpc_protocol::events::SessionEvent;
use acpc_protocol::remote_work::{BridgeClientMessage, MAX_BRIDGE_MESSAGE_BYTES};
use rust_i18n::t;
use serde::Serialize;
use serde_json::Value;

use crate::strings::bridge_messages::REST_LEFT_OUT;

const ROOM_AROUND_AN_EVENT: usize = 1024;
const LONGEST_TEXT: usize = 128 * 1024;
const LONGEST_LIST: usize = 4096;
const HALVINGS: u32 = 11;

pub fn encode_bridge_message(message: &BridgeClientMessage) -> serde_json::Result<String> {
    encode_within(MAX_BRIDGE_MESSAGE_BYTES, message)
}

pub fn encode_bridge_event(event: &SessionEvent) -> serde_json::Result<String> {
    encode_within(MAX_BRIDGE_MESSAGE_BYTES - ROOM_AROUND_AN_EVENT, event)
}

pub fn with_shorter_texts(value: &Value, longest_text: usize) -> Value {
    shortened(value, longest_text, usize::MAX)
}

pub fn add_unless_shortened(text: &mut String, addition: &str) {
    if !text.ends_with(t!(REST_LEFT_OUT).as_ref()) {
        text.push_str(addition);
    }
}

fn encode_within(most_bytes: usize, message: &impl Serialize) -> serde_json::Result<String> {
    let whole = serde_json::to_string(message)?;
    if whole.len() <= most_bytes {
        return Ok(whole);
    }
    let value = serde_json::to_value(message)?;
    let fitting = (0..=HALVINGS)
        .map(|halvings| shortened(&value, LONGEST_TEXT >> halvings, LONGEST_LIST >> halvings))
        .map(|value| value.to_string())
        .find(|encoded| encoded.len() <= most_bytes);
    Ok(fitting.unwrap_or(whole))
}

fn shortened(value: &Value, longest_text: usize, longest_list: usize) -> Value {
    let shorten = |value| shortened(value, longest_text, longest_list);
    match value {
        Value::String(text) if text.len() > longest_text => {
            let kept = text.floor_char_boundary(longest_text);
            let start = text.get(..kept).unwrap_or_default();
            Value::String(format!("{start}{}", t!(REST_LEFT_OUT)))
        }
        Value::Array(items) => items.iter().take(longest_list).map(shorten).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), shorten(value)))
            .collect(),
        _ => value.clone(),
    }
}
