use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acpc_protocol::events::Event;
use serde_json::Value;
use uuid::Uuid;

use crate::local_events::LocalEventStore;
use crate::local_events::subagent_assignments::SubagentAssignmentRecord;
use crate::prompts;

const TRACE_BUDGET_CHARS: usize = 64_000;
const TEXT_BUDGET_CHARS: usize = 16_000;
const COMPACT_SNAPSHOT_CHARS: usize = 24_000;
const COMPACT_TEXT_BYTES: usize = 16 * 1024;
const MAX_PROMPTS: usize = 8;
const MAX_ASSISTANT_MESSAGES: usize = 8;
const MAX_TOOL_CALLS: usize = 100;
const MAX_LOCATIONS: usize = 100;
const MAX_NOTICES: usize = 4;

mod digest;
mod resume;

use digest::{compact_trace_digest, digest_child_trace};
use resume::recovery_line;
pub(crate) use resume::{compile_progress_snapshot, compile_recovery_context};

fn inline_bounded(text: &str, limit: usize) -> String {
    bounded(
        &text.split_whitespace().collect::<Vec<_>>().join(" "),
        limit,
    )
}

fn bounded(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!(
            "{} [{} characters omitted]",
            &text[..end],
            text[end..].chars().count()
        ),
        None => text.to_owned(),
    }
}
