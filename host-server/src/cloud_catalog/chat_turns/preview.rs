use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;
use serde::Serialize;
use uuid::Uuid;

use crate::cloud_catalog::turn::TurnRequest;

pub(crate) const WAITING: &str = "waiting";

#[derive(Default)]
pub(crate) struct Preview {
    pub status: &'static str,
    request_id: Option<Uuid>,
    turn_id: Option<Uuid>,
    prompt: String,
    head: Option<i64>,
    error: Option<String>,
    waiting_behind: Option<usize>,
    text: String,
    text_version: u64,
    research: Option<ResearchRequest>,
    research_events: Vec<Event>,
}

#[derive(Serialize)]
pub(crate) struct AttemptState {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_behind: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub research: Option<ResearchRequest>,
}

#[derive(Serialize)]
pub(crate) struct PreviewEvent {
    #[serde(flatten)]
    state: AttemptState,
    #[serde(flatten)]
    piece: Option<TextPiece>,
    #[serde(flatten)]
    research: Option<ResearchPiece>,
}

#[derive(Serialize)]
struct TextPiece {
    start: usize,
    text: String,
}

#[derive(Serialize)]
struct ResearchPiece {
    events_start: usize,
    events: Vec<Event>,
}

#[derive(Default)]
pub(crate) struct PreviewReader {
    text_version: u64,
    bytes_read: usize,
    units_read: usize,
    events_read: usize,
}

impl Preview {
    pub(crate) fn idle() -> Self {
        Self {
            status: "idle",
            ..Self::default()
        }
    }

    pub(crate) fn starting(request: &TurnRequest) -> Self {
        Self {
            status: "starting",
            request_id: Some(request.request_id),
            turn_id: Some(request.turn_id),
            prompt: request.text.clone(),
            head: Some(request.after_seq),
            research: request.research.clone(),
            ..Self::default()
        }
    }

    pub(super) fn replace(&mut self, next: Self) {
        let text_version = self.text_version + 1;
        *self = Self {
            text_version,
            ..next
        };
    }

    pub(super) fn wait_behind(&mut self, others: usize) {
        self.status = WAITING;
        self.waiting_behind = Some(others);
    }

    pub(super) fn show_text(&mut self, text: &str) {
        if let Some(added) = text.strip_prefix(self.text.as_str()) {
            self.text.push_str(added);
        } else {
            text.clone_into(&mut self.text);
            self.text_version += 1;
        }
    }

    pub(super) fn show_research(&mut self, event: Event) {
        self.research_events.push(event);
    }

    pub(super) fn finish(&mut self, status: &'static str, head: i64, error: Option<String>) {
        self.status = status;
        self.head = Some(head);
        self.error = error;
        self.text = String::new();
    }

    pub(super) fn end_without_known_outcome(&mut self) -> bool {
        let is_running = !matches!(self.status, "saved" | "failed" | "cancelled");
        if is_running {
            self.status = "unknown";
        }
        is_running
    }

    pub(super) fn belongs_to(&self, attempt: Uuid) -> bool {
        self.request_id == Some(attempt) || self.turn_id == Some(attempt)
    }

    pub(super) fn state(&self) -> AttemptState {
        AttemptState {
            status: self.status,
            request_id: self.request_id,
            turn_id: self.turn_id,
            head: self.head,
            error: self.error.clone(),
            prompt: None,
            waiting_behind: self.waiting_behind.filter(|_| self.status == WAITING),
            research: None,
        }
    }
}

impl AttemptState {
    pub(crate) fn idle() -> Self {
        Preview::idle().state()
    }
}

impl From<AttemptState> for PreviewEvent {
    fn from(state: AttemptState) -> Self {
        Self {
            state,
            piece: None,
            research: None,
        }
    }
}

impl PreviewReader {
    pub(crate) fn read(&mut self, preview: &Preview) -> PreviewEvent {
        let mut state = preview.state();
        let starts_again = self.text_version != preview.text_version;
        if starts_again {
            state.prompt = Some(preview.prompt.clone());
            state.research.clone_from(&preview.research);
            *self = Self {
                text_version: preview.text_version,
                ..Self::default()
            };
        }
        let start = self.units_read;
        let added = preview.text.get(self.bytes_read..).unwrap_or_default();
        self.bytes_read += added.len();
        self.units_read += added.encode_utf16().count();
        let events_start = self.events_read;
        let events = preview
            .research_events
            .get(events_start..)
            .unwrap_or_default();
        self.events_read += events.len();
        PreviewEvent {
            research: (preview.research.is_some() && (starts_again || !events.is_empty())).then(
                || ResearchPiece {
                    events_start,
                    events: events.to_vec(),
                },
            ),
            state,
            piece: (starts_again || !added.is_empty()).then(|| TextPiece {
                start,
                text: added.to_owned(),
            }),
        }
    }
}
