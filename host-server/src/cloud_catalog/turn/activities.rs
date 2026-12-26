use acpc_core::{add_unless_shortened, with_shorter_texts};
use rust_i18n::t;
use serde_json::{Map, Value, json};

use crate::cloud_catalog::strings::HOSTED_CHAT_TOO_MANY_STEPS;

const MOST_BYTES: usize = 16 * 1024 * 1024;
const MOST_BYTES_AFTER_SHORTENING: usize = 12 * 1024 * 1024;
const SHORTEST_TEXT: usize = 256;
const SETTLED: &[&str] = &["completed", "failed", "cancelled", "done", "ok", "error"];

#[derive(Default)]
pub(super) struct Activities {
    entries: Vec<Activity>,
    bytes: usize,
}

struct Activity {
    subject: Subject,
    update: Map<String, Value>,
}

#[derive(PartialEq, Eq)]
enum Subject {
    Call(String),
    Worker(String),
    Usage,
}

enum Change {
    Fields,
    Piece,
    Removed,
}

impl Activities {
    pub(super) fn take_in(&mut self, update: &Value) -> anyhow::Result<()> {
        let Some((subject, change)) = subject_of(update) else {
            return Ok(());
        };
        let Some(fields) = update.as_object() else {
            return Ok(());
        };
        let known = self
            .entries
            .iter_mut()
            .rev()
            .find(|entry| entry.subject == subject);
        match (change, known) {
            (Change::Removed, _) => self.entries.retain(|entry| entry.subject != subject),
            (Change::Fields, Some(known)) => known.merge(fields),
            (Change::Fields, None) => self.entries.push(Activity {
                subject,
                update: fields.clone(),
            }),
            (Change::Piece, Some(known)) => known.add_piece(fields.get("content")),
            (Change::Piece, None) => return Ok(()),
        }
        self.bytes += size_of(update, usize::MAX);
        if self.bytes > MOST_BYTES {
            self.make_room()?;
        }
        Ok(())
    }

    pub(super) fn is_any_call_open(&self) -> bool {
        self.entries.iter().any(Activity::is_open_call)
    }

    pub(super) fn into_updates(self) -> Vec<Value> {
        self.entries
            .into_iter()
            .map(|entry| Value::Object(entry.update))
            .collect()
    }

    fn size(&self, longest_text: usize) -> usize {
        self.entries
            .iter()
            .flat_map(|entry| &entry.update)
            .map(|(name, value)| name.len() + size_of(value, longest_text))
            .sum()
    }

    fn make_room(&mut self) -> anyhow::Result<()> {
        let longest_text = std::iter::successors(Some(MOST_BYTES), |longest| Some(longest / 2))
            .take_while(|longest| *longest >= SHORTEST_TEXT)
            .find(|longest| self.size(*longest) <= MOST_BYTES_AFTER_SHORTENING)
            .ok_or_else(|| anyhow::anyhow!(t!(HOSTED_CHAT_TOO_MANY_STEPS).into_owned()))?;
        for value in self
            .entries
            .iter_mut()
            .flat_map(|entry| entry.update.values_mut())
        {
            if size_of(value, usize::MAX) > longest_text {
                *value = with_shorter_texts(value, longest_text);
            }
        }
        self.bytes = self.size(usize::MAX);
        Ok(())
    }
}

impl Activity {
    fn merge(&mut self, fields: &Map<String, Value>) {
        for (name, value) in fields {
            if name == "sessionUpdate" || is_empty(value) {
                continue;
            }
            let value = match name.as_str() {
                "content" => with_known_changes(self.update.get("content"), value),
                _ => value.clone(),
            };
            self.update.insert(name.clone(), value);
        }
    }

    fn add_piece(&mut self, piece: Option<&Value>) {
        let Some(piece) = piece else {
            return;
        };
        let content = self
            .update
            .entry("content")
            .or_insert_with(|| Value::Array(Vec::new()));
        if !content.is_array() {
            *content = Value::Array(vec![content.take()]);
        }
        let Some(items) = content.as_array_mut() else {
            return;
        };
        match (text_of(piece), items.last_mut().and_then(text_inside)) {
            (Some(added), Some(text)) => add_unless_shortened(text, added),
            (Some(added), None) => {
                items.push(json!({"type":"content","content":{"type":"text","text":added}}));
            }
            (None, _) => match piece {
                Value::Array(pieces) => items.extend(pieces.iter().cloned()),
                piece => items.push(piece.clone()),
            },
        }
    }

    fn is_open_call(&self) -> bool {
        matches!(self.subject, Subject::Call(_))
            && !self
                .update
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| SETTLED.contains(&status))
    }
}

fn subject_of(update: &Value) -> Option<(Subject, Change)> {
    let text = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| update.get(name).and_then(Value::as_str))
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let call = || text(&["toolCallId", "tool_call_id", "id"]).map(Subject::Call);
    match update.get("sessionUpdate")?.as_str()? {
        "tool_call" | "tool_call_update" => {
            let removed = update.get("deleted") == Some(&Value::Bool(true))
                || update.get("status").and_then(Value::as_str) == Some("deleted");
            let change = if removed {
                Change::Removed
            } else {
                Change::Fields
            };
            Some((call()?, change))
        }
        "tool_call_content_chunk" => Some((call()?, Change::Piece)),
        "subagent_update" => {
            let worker = text(&["sessionId", "subagentId"])?;
            Some((Subject::Worker(worker), Change::Fields))
        }
        "usage_update" => Some((Subject::Usage, Change::Fields)),
        _ => None,
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn is_file_change(item: &Value) -> bool {
    item.get("type").and_then(Value::as_str) == Some("diff")
}

fn with_known_changes(known: Option<&Value>, next: &Value) -> Value {
    let (Some(Value::Array(known)), Value::Array(next_items)) = (known, next) else {
        return next.clone();
    };
    if next_items.iter().any(is_file_change) {
        return next.clone();
    }
    known
        .iter()
        .filter(|item| is_file_change(item))
        .chain(next_items)
        .cloned()
        .collect()
}

fn text_of(piece: &Value) -> Option<&str> {
    piece
        .as_str()
        .or_else(|| piece.get("text")?.as_str())
        .or_else(|| piece.pointer("/content/text")?.as_str())
}

fn text_inside(item: &mut Value) -> Option<&mut String> {
    match item.pointer_mut("/content/text")? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

fn size_of(value: &Value, longest_text: usize) -> usize {
    match value {
        Value::String(text) => text.len().min(longest_text) + 2,
        Value::Array(items) => {
            2 + items
                .iter()
                .map(|item| size_of(item, longest_text))
                .sum::<usize>()
        }
        Value::Object(fields) => {
            2 + fields
                .iter()
                .map(|(name, value)| name.len() + 4 + size_of(value, longest_text))
                .sum::<usize>()
        }
        _ => 8,
    }
}
