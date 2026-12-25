use acpc_protocol::events::Event;
use acpc_protocol::orchestration::{
    ResearchPart, ResearchPassage, ResearchQuestion, ResearchRequest, ResearchUpdate,
};
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::instructions::{added_by_user, continue_run};
use super::strings::NO_EARLIER_RUN;
use crate::local_events::{LocalEventStore, PromptOfConversation};

const PASSAGES_LIMIT_BYTES: usize = 96 * 1024;

#[derive(Default)]
pub(super) struct EarlierRun {
    pub request: String,
    pub questions: Vec<ResearchQuestion>,
    pub passages: Vec<ResearchPassage>,
    added_by_user: Vec<String>,
}

pub(super) async fn continue_research(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    instruction: String,
) -> anyhow::Result<(ResearchRequest, String)> {
    let prompts = store.prompts_of_conversation(logical_session_id).await?;
    let last = prompts.iter().rev().find_map(|prompt| {
        let request = prompt.research.as_ref()?;
        Some((prompt.turn_id?, request))
    });
    let (turn_id, request) = last.ok_or_else(no_earlier_run)?;
    let request = ResearchRequest {
        depth: request.depth,
        continues: Some(turn_id),
    };
    Ok((
        request,
        instruction_or_first_request(&prompts, turn_id, instruction)?,
    ))
}

pub(crate) async fn continued_question(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    turn_id: Uuid,
    instruction: String,
) -> anyhow::Result<String> {
    let prompts = store.prompts_of_conversation(logical_session_id).await?;
    instruction_or_first_request(&prompts, turn_id, instruction)
}

fn instruction_or_first_request(
    prompts: &[PromptOfConversation],
    turn_id: Uuid,
    instruction: String,
) -> anyhow::Result<String> {
    let first_request = first_request(prompts, turn_id)?;
    Ok(if instruction.trim().is_empty() {
        first_request.to_owned()
    } else {
        instruction
    })
}

impl EarlierRun {
    pub(super) fn none(request: &str) -> Self {
        Self {
            request: request.to_owned(),
            ..Self::default()
        }
    }

    pub(super) async fn load(
        store: &LocalEventStore,
        logical_session_id: Uuid,
        turn_id: Uuid,
    ) -> anyhow::Result<Self> {
        let prompts = store.prompts_of_conversation(logical_session_id).await?;
        let runs = continued_runs(&prompts, turn_id);
        let run = runs.first().ok_or_else(no_earlier_run)?;
        let request = first_request(&prompts, turn_id)?;
        let next = prompts
            .iter()
            .find(|prompt| prompt.seq > run.seq && !prompt.steered);
        let end = match next {
            Some(next) => next.seq,
            None => store.head(logical_session_id).await?,
        };
        let earlier = Self {
            request: request.to_owned(),
            added_by_user: prompts
                .iter()
                .filter(|prompt| runs.iter().any(|run| run.turn_id == prompt.turn_id))
                .map(|prompt| prompt.text.clone())
                .filter(|text| text != request)
                .collect(),
            ..Self::default()
        };
        store
            .fold_range(
                logical_session_id,
                run.seq,
                end,
                earlier,
                |earlier, event| Ok(earlier.with(&event.event, turn_id)),
            )
            .await
    }

    fn with(mut self, event: &Event, turn_id: Uuid) -> Self {
        let Event::OrchestrationUpdate { update, .. } = event else {
            return self;
        };
        match ResearchUpdate::from_update(update) {
            Some(ResearchUpdate { turn_id: of, part }) if of == turn_id => match part {
                ResearchPart::Plan { questions } => self.questions = questions,
                ResearchPart::Passage(passage) => {
                    let known = self
                        .passages
                        .iter_mut()
                        .find(|saved| saved.id == passage.id);
                    match known {
                        Some(saved) => *saved = passage,
                        None => self.passages.push(passage),
                    }
                }
                _ => {}
            },
            _ => {}
        }
        self
    }

    pub(super) fn task(&self, instruction: &str) -> anyhow::Result<String> {
        let share = PASSAGES_LIMIT_BYTES / self.passages.len().max(1);
        let passages: Vec<_> = self
            .passages
            .iter()
            .map(|passage| {
                let end = passage.excerpt.floor_char_boundary(share);
                json!({
                    "id": passage.id,
                    "title": passage.title,
                    "address": passage.url,
                    "text": passage.excerpt.get(..end),
                })
            })
            .collect();
        let payload = json!({
            "request": self.request,
            "added_by_user": self.added_by_user,
            "plan": self.questions,
            "passages": passages,
        });
        let task = continue_run(&payload.to_string())?;
        if instruction == self.request {
            return Ok(task);
        }
        Ok(format!("{task}\n{}", added_by_user(instruction)?))
    }
}

fn continued_runs(prompts: &[PromptOfConversation], turn_id: Uuid) -> Vec<&PromptOfConversation> {
    let start_of = |turn_id: Uuid| {
        prompts
            .iter()
            .find(|prompt| prompt.turn_id == Some(turn_id) && prompt.research.is_some())
    };
    std::iter::successors(start_of(turn_id), |run| {
        let earlier = run.research.as_ref()?.continues.and_then(start_of)?;
        (earlier.seq < run.seq).then_some(earlier)
    })
    .collect()
}

fn first_request(prompts: &[PromptOfConversation], turn_id: Uuid) -> anyhow::Result<&str> {
    continued_runs(prompts, turn_id)
        .last()
        .map(|run| run.text.as_str())
        .ok_or_else(no_earlier_run)
}

fn no_earlier_run() -> anyhow::Error {
    anyhow::anyhow!(t!(NO_EARLIER_RUN))
}
