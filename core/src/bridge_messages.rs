use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::remote_work::{BRIDGE_REGISTRATION_BYTES, BridgeClientMessage};
use rust_i18n::t;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::strings::bridge_messages::{ANSWER_TOO_LARGE, REST_LEFT_OUT};

const ROOM_AROUND_AN_EVENT: usize = 1024;
const SHORTEST_TEXT: usize = 64;
const LONGEST_LIST: usize = 65_536;
const SHORTEST_LIST: usize = 16;
const RAW_FIELDS: [&str; 2] = ["rawInput", "rawOutput"];

pub struct EncodedRegistration {
    pub text: String,
    pub controls_follow: bool,
}

pub fn encode_bridge_registration(
    registration: BridgeClientMessage,
) -> serde_json::Result<EncodedRegistration> {
    let whole = serde_json::to_string(&registration)?;
    if whole.len() <= BRIDGE_REGISTRATION_BYTES {
        return Ok(EncodedRegistration {
            text: whole,
            controls_follow: false,
        });
    }
    let mut without_controls = registration;
    if let BridgeClientMessage::Register { controls, .. } = &mut without_controls {
        *controls = SessionControls::default();
    }
    Ok(EncodedRegistration {
        text: serde_json::to_string(&without_controls)?,
        controls_follow: true,
    })
}

pub fn encode_bridge_message(
    message: &BridgeClientMessage,
    most_bytes: usize,
) -> serde_json::Result<String> {
    if let Some(encoded) = encode_within(most_bytes, message)? {
        return Ok(encoded);
    }
    serde_json::to_string(&match message {
        BridgeClientMessage::Event { event } => BridgeClientMessage::Event {
            event: only_the_place_of(event),
        },
        BridgeClientMessage::Response { request_id, .. } => BridgeClientMessage::Response {
            request_id: *request_id,
            ok: false,
            payload: json!({"error": t!(ANSWER_TOO_LARGE)}),
        },
        BridgeClientMessage::Register { .. }
        | BridgeClientMessage::Controls { .. }
        | BridgeClientMessage::Heartbeat => BridgeClientMessage::Heartbeat,
    })
}

pub fn encode_bridge_event(event: &SessionEvent, most_bytes: usize) -> serde_json::Result<String> {
    let most_bytes = most_bytes.saturating_sub(ROOM_AROUND_AN_EVENT);
    match encode_within(most_bytes, event)? {
        Some(encoded) => Ok(encoded),
        None => serde_json::to_string(&only_the_place_of(event)),
    }
}

fn only_the_place_of(event: &SessionEvent) -> SessionEvent {
    SessionEvent {
        logical_session_id: event.logical_session_id,
        seq: event.seq,
        event: Event::AgentUpdate {
            update: json!({"sessionUpdate": "session_notice", "message": t!(REST_LEFT_OUT)}),
        },
    }
}

pub fn with_shorter_texts(value: &Value, longest_text: usize) -> Value {
    let longest = Longest {
        text: longest_text,
        list: usize::MAX,
    };
    shortened(value, longest, "", false)
}

pub fn add_unless_shortened(text: &mut String, addition: &str) {
    if !text.ends_with(t!(REST_LEFT_OUT).as_ref()) {
        text.push_str(addition);
    }
}

fn encode_within(
    most_bytes: usize,
    message: &impl Serialize,
) -> serde_json::Result<Option<String>> {
    let whole = serde_json::to_string(message)?;
    if whole.len() <= most_bytes {
        return Ok(Some(whole));
    }
    let value = without_pictures(serde_json::to_value(message)?);
    let without_pictures = value.to_string();
    if without_pictures.len() <= most_bytes {
        return Ok(Some(without_pictures));
    }
    let halved = |longest: &usize| Some(longest / 2);
    let texts = std::iter::successors(Some(most_bytes / 2), halved)
        .take_while(|longest_text| *longest_text >= SHORTEST_TEXT);
    let lists = std::iter::successors(Some(LONGEST_LIST), halved);
    let fitting = texts
        .zip(lists)
        .map(|(longest_text, longest_list)| Longest {
            text: longest_text,
            list: longest_list.max(SHORTEST_LIST),
        })
        .map(|longest| shortened(&value, longest, "", false).to_string())
        .find(|encoded| encoded.len() <= most_bytes);
    Ok(fitting)
}

#[derive(Clone, Copy)]
struct Longest {
    text: usize,
    list: usize,
}

fn shortened(value: &Value, longest: Longest, name: &str, raw: bool) -> Value {
    let raw = raw || RAW_FIELDS.contains(&name);
    match value {
        Value::String(text) if text.len() > longest.text => {
            let kept = text.floor_char_boundary(longest.text);
            let start = text.get(..kept).unwrap_or_default();
            Value::String(format!("{start}\n{}", t!(REST_LEFT_OUT)))
        }
        Value::Array(items) => {
            let kept = items.iter().take(longest.list);
            let mark = (items.len() > longest.list).then(|| rest_of_list(name, raw));
            kept.map(|item| shortened(item, longest, "", raw))
                .chain(mark.flatten())
                .collect()
        }
        Value::Object(fields) if is_picture(fields) && holds_longer_text(fields, longest.text) => {
            without_picture_data(fields.clone())
        }
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (name.clone(), shortened(value, longest, name, raw)))
            .collect(),
        _ => value.clone(),
    }
}

fn is_picture(fields: &Map<String, Value>) -> bool {
    fields.get("type").and_then(Value::as_str) == Some("image")
}

fn holds_longer_text(fields: &Map<String, Value>, longest: usize) -> bool {
    let nested = fields.get("source").and_then(|source| source.get("data"));
    let data = fields.get("data").or(nested).and_then(Value::as_str);
    data.is_some_and(|data| data.len() > longest)
}

fn without_picture_data(mut fields: Map<String, Value>) -> Value {
    fields.remove("data");
    fields.remove("source");
    fields.insert("omitted".to_owned(), Value::Bool(true));
    Value::Object(fields)
}

fn without_pictures(value: Value) -> Value {
    match value {
        Value::Array(items) => items.into_iter().map(without_pictures).collect(),
        Value::Object(fields) if is_picture(&fields) => without_picture_data(fields),
        Value::Object(fields) => fields
            .into_iter()
            .map(|(name, value)| (name, without_pictures(value)))
            .collect(),
        other => other,
    }
}

fn rest_of_list(name: &str, raw: bool) -> Option<Value> {
    let mark = t!(REST_LEFT_OUT);
    match name {
        _ if raw => Some(json!(mark)),
        "entries" => Some(json!({"content": mark, "priority": "medium", "status": "pending"})),
        "content" => Some(json!({"type": "content", "content": {"type": "text", "text": mark}})),
        _ => None,
    }
}
