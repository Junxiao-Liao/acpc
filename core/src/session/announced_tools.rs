use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::diagnostics::{Operation, Timed, Timing};

const DESCRIPTION: [&str; 5] = ["kind", "title", "name", "rawInput", "locations"];

#[derive(Default)]
pub(super) struct AnnouncedTools {
    open_calls: BTreeMap<String, OpenCall>,
}

struct OpenCall {
    described: Map<String, Value>,
    timing: Timing,
}

impl OpenCall {
    fn announced_now() -> Self {
        Self {
            described: Map::new(),
            timing: Timing::start(Operation::ToolCall),
        }
    }

    fn end(&self, failed: bool, session_id: Option<&str>) {
        let tool = ["name", "kind"]
            .iter()
            .find_map(|field| self.described.get(*field)?.as_str());
        self.timing.end(Timed {
            failed,
            subject: tool,
            session_id,
        });
    }
}

impl AnnouncedTools {
    pub(super) fn has_open_calls(&self) -> bool {
        !self.open_calls.is_empty()
    }

    pub(super) fn follow(&mut self, update: &Value, session_id: Option<&str>) {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        if !matches!(kind, Some("tool_call" | "tool_call_update")) {
            return;
        }
        let Some(id) = call_id(update) else {
            return;
        };
        let status = update.get("status").and_then(Value::as_str);
        if matches!(status, Some("completed" | "failed" | "cancelled")) {
            if let Some(call) = self.open_calls.remove(id) {
                call.end(status == Some("failed"), session_id);
            }
            return;
        }
        let call = self
            .open_calls
            .entry(id.to_owned())
            .or_insert_with(OpenCall::announced_now);
        for field in DESCRIPTION {
            if let Some(value) = update.get(field).filter(|value| !value.is_null()) {
                call.described.insert(field.to_owned(), value.clone());
            }
        }
    }

    pub(super) fn described(&self, update: &Value) -> Option<Value> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let is_call = matches!(kind, Some("tool_call" | "tool_call_update"));
        let known = call_id(update).and_then(|id| self.open_calls.get(id));
        let mut described = is_call.then(|| update.clone())?;
        if let (Some(known), Some(fields)) = (known, described.as_object_mut()) {
            add_missing(fields, &known.described);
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
                add_missing(fields, &known.described);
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
