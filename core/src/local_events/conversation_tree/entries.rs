use std::collections::HashMap;

use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::FormOutcome;
use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use super::merge::TreePart;
use crate::local_events::LocalEventStore;

#[derive(Clone, Debug)]
pub struct LeadEntry {
    pub first_seq: i64,
    pub last_seq: i64,
    pub kind: LeadEntryKind,
}

#[derive(Clone, Debug)]
pub enum LeadEntryKind {
    Answer {
        message_id: Option<String>,
        text: String,
    },
    Thought {
        message_id: Option<String>,
        text: String,
    },
    Tool {
        call: Value,
    },
    WorkerMessage {
        worker: String,
        text: String,
        stop_reason: Option<String>,
    },
    Permission {
        subject: String,
        decision: PermissionDecision,
    },
    Question {
        subject: String,
        outcome: FormOutcome,
    },
}

pub async fn part_entries(
    store: &LocalEventStore,
    part: &TreePart,
) -> anyhow::Result<Vec<LeadEntry>> {
    let lead = part.owner.to_string();
    let rows = toasty::sql::query(include_str!("lead_entries.sql"))
        .bind(lead.as_str())
        .bind(part.first_seq)
        .bind(part.last_seq)
        .exec(&mut store.db())
        .await?;
    let events = rows.iter().filter_map(|row| {
        let fields = &row.as_record()?.fields;
        let seq = crate::db::value_as_i64(fields.first()?)?;
        let payload = crate::db::value_as_string(fields.get(1)?)?;
        Some((seq, serde_json::from_str::<Event>(&payload).ok()?))
    });
    let mut entries = LeadEntries::default();
    for (seq, event) in events {
        entries.apply(&lead, seq, event);
    }
    Ok(entries.list)
}

#[derive(Default)]
struct LeadEntries {
    list: Vec<LeadEntry>,
    subjects: HashMap<Uuid, String>,
}

impl LeadEntries {
    fn apply(&mut self, lead: &str, seq: i64, event: Event) {
        match event {
            Event::AgentUpdate { update } | Event::OrchestrationUpdate { update, .. } => {
                self.apply_update(lead, seq, update);
            }
            Event::PermissionRequested { card } => {
                self.subjects.insert(card.decision_id, card.summary());
            }
            Event::ElicitationRequested { card } => {
                self.subjects.insert(card.decision_id, card.message);
            }
            Event::PermissionResolved {
                decision_id,
                decision,
                ..
            } => {
                if let Some(subject) = self.subjects.remove(&decision_id) {
                    self.add(seq, LeadEntryKind::Permission { subject, decision });
                }
            }
            Event::ElicitationResolved {
                decision_id,
                outcome,
                ..
            } => {
                if let Some(subject) = self.subjects.remove(&decision_id) {
                    self.add(seq, LeadEntryKind::Question { subject, outcome });
                }
            }
            _ => {}
        }
    }

    fn apply_update(&mut self, lead: &str, seq: i64, update: Value) {
        let kind = text_of(&update, "sessionUpdate").unwrap_or_default();
        match kind {
            "agent_message" | "agent_message_chunk" | "agent_thought" | "agent_thought_chunk" => {
                self.apply_text(seq, &update);
            }
            "tool_call" | "tool_call_update" | "tool_call_content_chunk" => {
                self.apply_tool(seq, update);
            }
            "session_message" if text_of(&update, "recipientSessionId") == Some(lead) => {
                let text = content_text(update.get("content")).unwrap_or_default();
                if text.trim().is_empty() {
                    return;
                }
                let worker = text_of(&update, "worker_name")
                    .or_else(|| text_of(&update, "senderSessionId"))
                    .unwrap_or_default()
                    .to_owned();
                let stop_reason = text_of(&update, "terminalStopReason").map(str::to_owned);
                self.add(
                    seq,
                    LeadEntryKind::WorkerMessage {
                        worker,
                        text,
                        stop_reason,
                    },
                );
            }
            _ => {}
        }
    }

    fn add(&mut self, seq: i64, kind: LeadEntryKind) {
        self.list.push(LeadEntry {
            first_seq: seq,
            last_seq: seq,
            kind,
        });
    }

    fn apply_text(&mut self, seq: i64, update: &Value) {
        let kind = text_of(update, "sessionUpdate").unwrap_or_default();
        let is_thought = kind.starts_with("agent_thought");
        let is_whole = !kind.ends_with("_chunk");
        let id = text_of(update, "messageId")
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let known = self.known_text(is_thought, id.as_deref());
        if is_whole && update.get("content").is_some_and(Value::is_null) {
            if let Some(index) = known.filter(|_| id.is_some()) {
                self.list.remove(index);
            }
            return;
        }
        let Some(added) = content_text(update.get("content")).filter(|text| !text.is_empty())
        else {
            return;
        };
        if let Some(entry) = known.and_then(|index| self.list.get_mut(index))
            && let LeadEntryKind::Answer { text, .. } | LeadEntryKind::Thought { text, .. } =
                &mut entry.kind
        {
            if is_whole {
                text.clear();
            }
            text.push_str(&added);
            entry.last_seq = seq;
            return;
        }
        self.add(
            seq,
            if is_thought {
                LeadEntryKind::Thought {
                    message_id: id,
                    text: added,
                }
            } else {
                LeadEntryKind::Answer {
                    message_id: id,
                    text: added,
                }
            },
        );
    }

    fn known_text(&self, is_thought: bool, id: Option<&str>) -> Option<usize> {
        let same = |entry: &LeadEntry| match &entry.kind {
            LeadEntryKind::Answer { message_id, .. } => !is_thought && message_id.as_deref() == id,
            LeadEntryKind::Thought { message_id, .. } => is_thought && message_id.as_deref() == id,
            _ => false,
        };
        match id {
            Some(_) => self.list.iter().rposition(same),
            None => self.list.len().checked_sub(1).filter(|_| {
                let last = self.list.last();
                last.is_some_and(same)
            }),
        }
    }

    fn apply_tool(&mut self, seq: i64, mut update: Value) {
        let id = tool_call_id(&update).map(str::to_owned);
        let known = id.as_deref().and_then(|id| {
            self.list.iter().rposition(|entry| {
                matches!(&entry.kind, LeadEntryKind::Tool { call } if tool_call_id(call) == Some(id))
            })
        });
        let is_removed = text_of(&update, "status") == Some("deleted")
            || update.get("deleted").and_then(Value::as_bool) == Some(true);
        if is_removed {
            if let Some(index) = known {
                self.list.remove(index);
            }
            return;
        }
        let is_chunk = text_of(&update, "sessionUpdate") == Some("tool_call_content_chunk");
        match known.and_then(|index| self.list.get_mut(index)) {
            Some(entry) => {
                entry.last_seq = seq;
                if let LeadEntryKind::Tool { call } = &mut entry.kind {
                    if is_chunk {
                        append_content(call, update.get_mut("content").map(Value::take));
                    } else {
                        merge_fields(call, update);
                    }
                }
            }
            None if is_chunk => {}
            None => self.add(seq, LeadEntryKind::Tool { call: update }),
        }
    }
}

fn append_content(call: &mut Value, added: Option<Value>) {
    let Some((fields, added)) = call.as_object_mut().zip(added) else {
        return;
    };
    match fields.get_mut("content") {
        Some(Value::Array(parts)) => parts.push(added),
        _ => {
            fields.insert("content".to_owned(), Value::Array(vec![added]));
        }
    }
}

fn merge_fields(call: &mut Value, update: Value) {
    if let (Some(fields), Value::Object(update)) = (call.as_object_mut(), update) {
        fields.extend(update.into_iter().filter(|(_, value)| !value.is_null()));
    }
}

fn text_of<'a>(update: &'a Value, field: &str) -> Option<&'a str> {
    update.get(field).and_then(Value::as_str)
}

fn tool_call_id(update: &Value) -> Option<&str> {
    ["toolCallId", "tool_call_id", "id"]
        .into_iter()
        .find_map(|field| text_of(update, field))
        .filter(|id| !id.is_empty())
}

fn content_text(content: Option<&Value>) -> Option<String> {
    let content = content?;
    match content.as_array() {
        Some(parts) => Some(
            parts
                .iter()
                .filter_map(|part| {
                    text_of(part, "text").or_else(|| part.pointer("/content/text")?.as_str())
                })
                .collect(),
        ),
        None => text_of(content, "text").map(str::to_owned),
    }
}
