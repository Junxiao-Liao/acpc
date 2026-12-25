use acpc_protocol::orchestration::QuestionState;
use rust_i18n::t;

use crate::strings::research as strings;

pub(crate) fn question_mark(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Open => "○",
        QuestionState::Answered => "✓",
        QuestionState::Unanswered => "–",
    }
}

pub(crate) fn source_count(sources: usize) -> String {
    match sources {
        1 => t!(strings::ONE_SOURCE),
        sources => t!(strings::SOURCES, sources = sources),
    }
    .into_owned()
}

pub(crate) fn run_time(elapsed_ms: u64) -> String {
    let seconds = elapsed_ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
