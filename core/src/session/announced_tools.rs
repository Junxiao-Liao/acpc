use std::collections::BTreeMap;

use serde_json::{Map, Value};

const DESCRIPTION: [&str; 5] = ["kind", "title", "name", "rawInput", "locations"];

#[derive(Default)]
pub(super) struct AnnouncedTools {
    open_calls: BTreeMap<String, Map<String, Value>>,
}

impl AnnouncedTools {
    pub(super) fn has_open_calls(&self) -> bool {
        !self.open_calls.is_empty()
    }

    pub(super) fn follow(&mut self, update: &Value) {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        if !matches!(kind, Some("tool_call" | "tool_call_update")) {
            return;
        }
        let Some(id) = call_id(update) else {
            return;
        };
        let status = update.get("status").and_then(Value::as_str);
        if matches!(status, Some("completed" | "failed" | "cancelled")) {
            self.open_calls.remove(id);
            return;
        }
        let known = self.open_calls.entry(id.to_owned()).or_default();
        for field in DESCRIPTION {
            if let Some(value) = update.get(field).filter(|value| !value.is_null()) {
                known.insert(field.to_owned(), value.clone());
            }
        }
    }

    pub(super) fn described(&self, update: &Value) -> Option<Value> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let is_call = matches!(kind, Some("tool_call" | "tool_call_update"));
        let known = call_id(update).and_then(|id| self.open_calls.get(id));
        let mut described = is_call.then(|| update.clone())?;
        if let (Some(known), Some(fields)) = (known, described.as_object_mut()) {
            add_missing(fields, known);
        }
        Some(described)
    }

    pub(super) fn complete(&self, mut request: Value) -> Value {
        for place in ["/toolCall", "/subject/toolCall"] {
            let Some(tool_call) = request.pointer_mut(place) else {
                continue;
            };
            let known = call_id(tool_call).and_then(|id| self.open_calls.get(id));
            if let (Some(known), Some(fields)) = (known, tool_call.as_object_mut()) {
                add_missing(fields, known);
            }
        }
        request
    }
}

fn add_missing(fields: &mut Map<String, Value>, known: &Map<String, Value>) {
    for (field, value) in known {
        if fields.get(field).is_none_or(Value::is_null) {
            fields.insert(field.clone(), value.clone());
        }
    }
}

fn call_id(tool_call: &Value) -> Option<&str> {
    tool_call.get("toolCallId").and_then(Value::as_str)
}
