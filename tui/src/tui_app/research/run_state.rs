use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use acpc_core::research::{REPORT_MESSAGE_PREFIX, RESEARCH_SCOPE};
use acpc_protocol::orchestration::{
    CheckingAgent, CitationState, ResearchActivityKind, ResearchCitation, ResearchEndReason,
    ResearchPart, ResearchPassage, ResearchQuestion, ResearchStep, ResearchUpdate,
};
use serde_json::Value;
use uuid::Uuid;

use crate::research_text::run_time;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::state_updates::message_text;
use crate::tui_app::workers_rows::WorkersRow;

const DEEPEST_AGENT: usize = 8;

pub(crate) struct ResearchRun {
    pub started_at: Option<Instant>,
    pub step: ResearchStep,
    pub questions: Vec<ResearchQuestion>,
    pub passages: Vec<ResearchPassage>,
    pub activity: Vec<Activity>,
    pub report: Option<Report>,
    pub end: Option<RunEnd>,
}

pub(crate) struct Activity {
    id: String,
    pub kind: ResearchActivityKind,
    pub text: String,
    pub worker: Option<String>,
}

#[derive(Default)]
pub(crate) struct Report {
    pub text: String,
    pub citations: Vec<ResearchCitation>,
    pub checked_by: Option<CheckingAgent>,
}

pub(crate) struct RunEnd {
    pub reason: ResearchEndReason,
    pub message: Option<String>,
    elapsed_ms: Option<u64>,
}

pub(crate) struct Source<'a> {
    pub number: Option<usize>,
    pub page: &'a str,
    pub title: &'a str,
    pub passages: Vec<&'a ResearchPassage>,
}

impl ResearchRun {
    fn new(started_at: Option<Instant>) -> Self {
        Self {
            started_at,
            step: ResearchStep::Research,
            questions: Vec::new(),
            passages: Vec::new(),
            activity: Vec::new(),
            report: None,
            end: None,
        }
    }

    pub(crate) fn elapsed_ms(&self) -> Option<u64> {
        match &self.end {
            Some(end) => end.elapsed_ms,
            None => self
                .started_at
                .map(|started| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
        }
    }

    pub(crate) fn time_label(&self) -> Option<String> {
        self.elapsed_ms().map(run_time)
    }

    pub(crate) fn pages_with_passages(&self) -> usize {
        self.passages
            .iter()
            .map(ResearchPassage::page)
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub(crate) fn cited_sources(&self) -> usize {
        self.citations()
            .iter()
            .map(|citation| citation.source)
            .max()
            .unwrap_or_default()
    }

    pub(crate) fn citations(&self) -> &[ResearchCitation] {
        self.report
            .as_ref()
            .map_or_default(|report| report.citations.as_slice())
    }

    pub(crate) fn citations_in_state(&self, state: CitationState) -> usize {
        self.citations()
            .iter()
            .filter(|citation| citation.state == state)
            .count()
    }

    pub(crate) fn sources(&self) -> Vec<Source<'_>> {
        let numbers: BTreeMap<&str, usize> = self
            .citations()
            .iter()
            .filter_map(|citation| {
                let passage = self
                    .passages
                    .iter()
                    .find(|passage| passage.id == citation.passage)?;
                Some((passage.page(), citation.source))
            })
            .collect();
        let mut sources: Vec<Source<'_>> = Vec::new();
        for passage in &self.passages {
            let page = passage.page();
            match sources.iter_mut().find(|source| source.page == page) {
                Some(source) => source.passages.push(passage),
                None => sources.push(Source {
                    number: numbers.get(page).copied(),
                    page,
                    title: &passage.title,
                    passages: vec![passage],
                }),
            }
        }
        sources.sort_by_key(|source| source.number.unwrap_or(usize::MAX));
        sources
    }

    fn add(&mut self, part: ResearchPart) {
        match part {
            ResearchPart::Plan { questions } => self.questions = questions,
            ResearchPart::Passage(passage) => {
                match self
                    .passages
                    .iter_mut()
                    .find(|known| known.id == passage.id)
                {
                    Some(known) => *known = passage,
                    None => self.passages.push(passage),
                }
            }
            ResearchPart::Activity {
                id,
                kind,
                text,
                worker,
            } => {
                let activity = Activity {
                    id,
                    kind,
                    text,
                    worker,
                };
                match self
                    .activity
                    .iter_mut()
                    .find(|known| known.id == activity.id)
                {
                    Some(known) => *known = activity,
                    None => self.activity.push(activity),
                }
            }
            ResearchPart::Step { step } => self.step = step,
            ResearchPart::Report {
                citations,
                checked_by,
                ..
            } => {
                let report = self.report.get_or_insert_default();
                report.citations = citations;
                report.checked_by = checked_by;
            }
            ResearchPart::End {
                reason,
                message,
                elapsed_ms,
                ..
            } => {
                self.end = Some(RunEnd {
                    reason,
                    message,
                    elapsed_ms: Some(elapsed_ms),
                });
            }
        }
    }
}

pub(crate) fn start_research(state: &mut TuiState, turn_id: Uuid, live: bool) {
    forget_agents_of_earlier_runs(state);
    let run = run_of_turn(state, turn_id);
    run.started_at = live.then(Instant::now);
}

fn forget_agents_of_earlier_runs(state: &mut TuiState) {
    let agents: Vec<_> = state
        .streaming
        .workers
        .iter()
        .filter(|(_, node)| state.is_research_agent(&node.session_id))
        .map(|(key, _)| key.clone())
        .collect();
    for key in agents {
        state.streaming.workers.remove(&key);
        if state.streaming.selected_workers_row == Some(WorkersRow::Worker(key)) {
            state.streaming.selected_workers_row = None;
        }
    }
}

pub(crate) fn apply_research_update(state: &mut TuiState, update: &Value) {
    if let Some(ResearchUpdate { turn_id, part }) = ResearchUpdate::from_update(update) {
        run_of_turn(state, turn_id).add(part);
        state.bump_transcript();
    }
}

pub(crate) fn apply_report_message(state: &mut TuiState, update: &Value) -> bool {
    let turn_id = update
        .get("messageId")
        .and_then(Value::as_str)
        .and_then(|id| id.strip_prefix(REPORT_MESSAGE_PREFIX))
        .and_then(|id| Uuid::parse_str(id).ok());
    let (Some(turn_id), Some(text)) = (turn_id, update.get("content").and_then(message_text))
    else {
        return false;
    };
    let run = run_of_turn(state, turn_id);
    run.report.get_or_insert_default().text = text;
    state.bump_transcript();
    true
}

pub(crate) fn end_research_turn(
    state: &mut TuiState,
    turn_id: Option<Uuid>,
    reason: ResearchEndReason,
    message: Option<String>,
) -> bool {
    let Some(run) = turn_id.and_then(|id| state.streaming.research_runs.get_mut(&id)) else {
        return false;
    };
    let elapsed_ms = run.elapsed_ms();
    run.end.get_or_insert(RunEnd {
        reason,
        message,
        elapsed_ms,
    });
    state.bump_transcript();
    true
}

fn run_of_turn(state: &mut TuiState, turn_id: Uuid) -> &mut ResearchRun {
    if !state.streaming.research_runs.contains_key(&turn_id) {
        state.push_row(TranscriptItem::Research(turn_id));
    }
    state
        .streaming
        .research_runs
        .entry(turn_id)
        .or_insert_with(|| ResearchRun::new(None))
}

impl TuiState {
    pub(crate) fn research_is_active(&self) -> bool {
        self.session
            .active_turn
            .is_some_and(|turn| self.streaming.research_runs.contains_key(&turn))
    }

    fn active_research(&self) -> Option<&ResearchRun> {
        let turn = self.session.active_turn?;
        self.streaming.research_runs.get(&turn)
    }

    pub(crate) fn researches(&self) -> bool {
        self.active_research().is_some()
    }

    pub(crate) fn research_takes_text(&self) -> bool {
        self.active_research()
            .is_some_and(|run| matches!(run.step, ResearchStep::Research | ResearchStep::Write))
    }

    pub(crate) fn is_research_agent(&self, session_id: &str) -> bool {
        self.research_scope(session_id).is_some()
    }

    pub(crate) fn research_scope<'a>(&'a self, session_id: &'a str) -> Option<&'a str> {
        let parent = |session_id: &&'a str| {
            self.streaming
                .workers
                .values()
                .find(|node| node.session_id == *session_id)
                .map(|node| node.parent_session_id.as_str())
        };
        std::iter::successors(Some(session_id), parent)
            .take(DEEPEST_AGENT)
            .find_map(|session| session.strip_prefix(RESEARCH_SCOPE))
    }
}
