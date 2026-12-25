use std::collections::HashSet;

use acpc_protocol::events::Event;
use acpc_protocol::orchestration::{
    QuestionState, ResearchPart, ResearchPassage, ResearchQuestion, ResearchUpdate,
};
use rust_i18n::t;
use serde_json::Value;

use crate::orchestration_output::worker_state_line;
use crate::strings::research as strings;

const LEAD_TIER: &str = "middle";

#[derive(Default)]
pub(super) struct ResearchDisplay {
    questions: Vec<ResearchQuestion>,
    pages: HashSet<String>,
    cited_sources: Option<usize>,
}

impl ResearchDisplay {
    pub(super) fn lines(&mut self, event: &Event) -> Vec<String> {
        let Event::OrchestrationUpdate { update, .. } = event else {
            return Vec::new();
        };
        match ResearchUpdate::from_update(update).map(|update| update.part) {
            Some(ResearchPart::Plan { questions }) => self.changed_questions(questions),
            Some(ResearchPart::Passage(passage)) => self.new_page(&passage).into_iter().collect(),
            Some(ResearchPart::End { elapsed_ms, .. }) => self.summary(elapsed_ms),
            Some(ResearchPart::Report { citations, .. }) => {
                let sources = citations.iter().map(|citation| citation.source).max();
                self.cited_sources = Some(sources.unwrap_or_default());
                Vec::new()
            }
            Some(ResearchPart::Activity { .. } | ResearchPart::Step { .. }) => Vec::new(),
            None => worker_progress(update).into_iter().collect(),
        }
    }

    fn changed_questions(&mut self, questions: Vec<ResearchQuestion>) -> Vec<String> {
        let lines = questions
            .iter()
            .filter(|question| !self.questions.contains(question))
            .map(|question| {
                let mark = match question.state {
                    QuestionState::Open => "○",
                    QuestionState::Answered => "✓",
                    QuestionState::Unanswered => "–",
                };
                format!("{mark} {}", question.text)
            })
            .collect();
        self.questions = questions;
        lines
    }

    fn new_page(&mut self, passage: &ResearchPassage) -> Option<String> {
        let page = passage.url.split('#').next().unwrap_or(&passage.url);
        self.pages
            .insert(page.to_owned())
            .then(|| format!("{} · {}", passage.title, passage.url))
    }

    fn summary(&self, elapsed_ms: u64) -> Vec<String> {
        let Some(sources) = self.cited_sources else {
            return Vec::new();
        };
        let seconds = elapsed_ms / 1000;
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let summary = match sources {
            1 => t!(strings::ONE_SOURCE, time = time),
            sources => t!(strings::SOURCES, sources = sources, time = time),
        }
        .into_owned();
        vec![summary, String::new()]
    }
}

fn worker_progress(update: &Value) -> Option<String> {
    let is = |key: &str, value: &str| update.get(key).and_then(Value::as_str) == Some(value);
    (is("sessionUpdate", "subagent_update") && !is("tier", LEAD_TIER))
        .then(|| worker_state_line(update))
        .flatten()
}
