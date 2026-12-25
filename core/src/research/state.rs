use acpc_protocol::orchestration::{
    PassageOrigin, QuestionState, ResearchOperation, ResearchPart, ResearchPassage,
    ResearchQuestion, ResearchStep, ResearchUpdate,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::instructions::open_page_first;
use super::limits::ResearchLimits;
use super::seat::ResearchMessage;
use super::seen::{SeenByTools, page_address};
use crate::orchestration::projection::{ProjectionSender, publish, scoped};

pub(super) struct ResearchProgress {
    pub sender: ProjectionSender,
    pub session_id: String,
    pub turn_id: Uuid,
}

impl ResearchProgress {
    async fn show(&self, part: ResearchPart) {
        let turn_id = self.turn_id;
        let update = ResearchUpdate { turn_id, part }.to_update();
        let _ = publish(&self.sender, scoped(&self.session_id, update)).await;
    }
}

pub(super) struct ReportDraft {
    pub title: String,
    pub body: String,
}

pub(super) struct ResearchState {
    limits: ResearchLimits,
    questions: Vec<ResearchQuestion>,
    pub(super) passages: Vec<ResearchPassage>,
    pub(super) seen: SeenByTools,
    step: ResearchStep,
    pub(super) published: Option<ReportDraft>,
    pub(super) final_answer: Option<String>,
    pub(super) no_web_access: Option<String>,
}

impl ResearchState {
    pub(super) fn new(limits: ResearchLimits) -> Self {
        Self {
            limits,
            questions: Vec::new(),
            passages: Vec::new(),
            seen: SeenByTools::default(),
            step: ResearchStep::Research,
            published: None,
            final_answer: None,
            no_web_access: None,
        }
    }

    pub(super) async fn follow(
        mut self,
        mut inbox: mpsc::Receiver<ResearchMessage>,
        progress: &ResearchProgress,
    ) -> Self {
        progress.show(ResearchPart::Step { step: self.step }).await;
        while let Some(message) = inbox.recv().await {
            let parts = match message {
                ResearchMessage::RunOver => break,
                ResearchMessage::Operation { operation, reply } => {
                    let (result, parts) = match self.apply(operation) {
                        Ok((result, parts)) => (Ok(result.to_string()), parts),
                        Err(problem) => (Err(problem), Vec::new()),
                    };
                    let _ = reply.send(result);
                    parts
                }
                ResearchMessage::ToolEvent { worker, update } => self
                    .seen
                    .add(worker.as_deref(), &update)
                    .map(|activity| ResearchPart::Activity {
                        id: activity.id,
                        kind: activity.request.kind,
                        text: activity.request.text,
                        worker,
                    })
                    .into_iter()
                    .collect(),
                ResearchMessage::FinalAnswer { text, reply } => {
                    self.final_answer = Some(text).filter(|text| !text.trim().is_empty());
                    let reported = self.published.is_some() || self.no_web_access.is_some();
                    let _ = reply.send(reported);
                    Vec::new()
                }
            };
            for part in parts {
                progress.show(part).await;
            }
        }
        for part in self.look_again_for_origins() {
            progress.show(part).await;
        }
        self
    }

    fn apply(
        &mut self,
        operation: ResearchOperation,
    ) -> Result<(Value, Vec<ResearchPart>), String> {
        match operation {
            ResearchOperation::SetPlan { questions } => self.set_plan(questions),
            ResearchOperation::SavePassage {
                url,
                title,
                excerpt,
            } => self.save_passage(url, title, excerpt),
            ResearchOperation::PublishReport { title, body } => {
                self.published = Some(ReportDraft { title, body });
                self.no_web_access = None;
                let mut parts = self.look_again_for_origins();
                parts.extend(self.enter(ResearchStep::Write));
                Ok((accepted(), parts))
            }
            ResearchOperation::NoWebAccess { reason } => {
                self.published = None;
                self.no_web_access = Some(reason);
                Ok((accepted(), Vec::new()))
            }
        }
    }

    fn set_plan(
        &mut self,
        questions: Vec<ResearchQuestion>,
    ) -> Result<(Value, Vec<ResearchPart>), String> {
        let limit = self.limits.questions;
        if questions.len() > limit {
            return Err(format!(
                "a plan has at most {limit} questions (got {})",
                questions.len()
            ));
        }
        self.questions.clone_from(&questions);
        let any_open = questions
            .iter()
            .any(|question| question.state == QuestionState::Open);
        let step = if any_open {
            ResearchStep::Research
        } else {
            ResearchStep::Write
        };
        let mut parts = vec![ResearchPart::Plan { questions }];
        parts.extend(self.enter(step));
        Ok((accepted(), parts))
    }

    fn save_passage(
        &mut self,
        url: String,
        title: String,
        excerpt: String,
    ) -> Result<(Value, Vec<ResearchPart>), String> {
        let origin = self.seen.origin(&url, &excerpt);
        let known = self.passages.iter().position(|passage| {
            page_address(&passage.url) == page_address(&url) && passage.excerpt == excerpt
        });
        let limit = self.limits.passages;
        if known.is_none() && self.passages.len() >= limit {
            return Err(format!(
                "all {limit} passages of this research are saved; write the report from them"
            ));
        }
        let index = known.unwrap_or(self.passages.len());
        if known.is_none() {
            self.passages.push(ResearchPassage {
                id: format!("p{}", index + 1),
                url,
                title,
                excerpt,
                origin,
            });
        }
        let saved = self.passages.len();
        let passage = self
            .passages
            .get_mut(index)
            .ok_or_else(|| "the passage could not be saved".to_owned())?;
        let improved = better_origin(passage, origin);
        let mut result = json!({
            "id": passage.id,
            "origin": passage.origin,
            "saved": saved,
            "limit": limit,
        });
        if passage.origin == PassageOrigin::Unseen
            && let Some(fields) = result.as_object_mut()
        {
            let note = open_page_first().map_err(|error| format!("{error:#}"))?;
            fields.insert("note".to_owned(), json!(note));
        }
        let changed = (known.is_none() || improved)
            .then(|| ResearchPart::Passage(passage.clone()))
            .into_iter()
            .collect();
        Ok((result, changed))
    }

    fn look_again_for_origins(&mut self) -> Vec<ResearchPart> {
        let seen = &self.seen;
        self.passages
            .iter_mut()
            .filter_map(|passage| {
                let origin = seen.origin(&passage.url, &passage.excerpt);
                better_origin(passage, origin).then(|| ResearchPart::Passage(passage.clone()))
            })
            .collect()
    }

    fn enter(&mut self, step: ResearchStep) -> Option<ResearchPart> {
        (std::mem::replace(&mut self.step, step) != step).then_some(ResearchPart::Step { step })
    }
}

fn accepted() -> Value {
    json!({"accepted": true})
}

fn better_origin(passage: &mut ResearchPassage, origin: PassageOrigin) -> bool {
    let certainty = |origin| match origin {
        PassageOrigin::ToolOutput => 2,
        PassageOrigin::ToolUrl => 1,
        PassageOrigin::Unseen => 0,
    };
    let better = certainty(origin) > certainty(passage.origin);
    if better {
        passage.origin = origin;
    }
    better
}
