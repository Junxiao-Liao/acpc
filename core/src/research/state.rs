use std::sync::Arc;

use acpc_protocol::orchestration::{
    PassageOrigin, QuestionState, ResearchOperation, ResearchPart, ResearchPassage,
    ResearchQuestion, ResearchStep, ResearchUpdate,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::added_text::AddedText;
use super::earlier_run::EarlierRun;
use super::instructions::open_page_first;
use super::limits::ResearchLimits;
use super::review::{AfterAnswer, ReportDraft, ReportReview};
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

pub(super) struct ResearchState {
    limits: ResearchLimits,
    passage_limit: usize,
    added_text: Arc<AddedText>,
    questions: Vec<ResearchQuestion>,
    pub(super) passages: Vec<ResearchPassage>,
    pub(super) seen: SeenByTools,
    step: ResearchStep,
    question: String,
    pub(super) review: ReportReview,
    pub(super) final_answer: Option<String>,
    pub(super) no_web_access: Option<String>,
}

impl ResearchState {
    pub(super) fn new(
        limits: ResearchLimits,
        added_text: Arc<AddedText>,
        earlier: EarlierRun,
    ) -> Self {
        Self {
            limits,
            passage_limit: earlier.passages.len() + limits.passages,
            added_text,
            questions: earlier.questions,
            passages: earlier.passages,
            seen: SeenByTools::default(),
            step: ResearchStep::Research,
            question: earlier.request,
            review: ReportReview::default(),
            final_answer: None,
            no_web_access: None,
        }
    }

    pub(super) async fn follow(
        mut self,
        mut inbox: mpsc::Receiver<ResearchMessage>,
        progress: &ResearchProgress,
    ) -> Self {
        for part in self.start() {
            progress.show(part).await;
        }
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
                ResearchMessage::KeepDraft { answer } => {
                    self.review.keep_draft(&answer, &self.question);
                    Vec::new()
                }
                ResearchMessage::LeadAnswered { answer, reply } => {
                    let mut parts = self.look_again_for_origins();
                    let next = self.lead_answered(answer);
                    parts.extend(self.enter_review(&next));
                    let _ = reply.send(next);
                    parts
                }
                ResearchMessage::Checked { statements, by } => {
                    self.review.add_checked(statements, by);
                    Vec::new()
                }
                ResearchMessage::CheckOver { reply } => {
                    let next = self.review.after_check();
                    let step = self.enter_review(&next);
                    let _ = reply.send(next);
                    step.into_iter().collect()
                }
            };
            for part in parts {
                progress.show(part).await;
            }
        }
        self.added_text.close();
        for part in self.look_again_for_origins() {
            progress.show(part).await;
        }
        self
    }

    fn start(&self) -> Vec<ResearchPart> {
        let plan = (!self.questions.is_empty()).then(|| ResearchPart::Plan {
            questions: self.questions.clone(),
        });
        plan.into_iter()
            .chain(self.passages.iter().cloned().map(ResearchPart::Passage))
            .chain([ResearchPart::Step { step: self.step }])
            .collect()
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
                self.review
                    .publish(ReportDraft::new(&title, &body), &self.passages)?;
                self.no_web_access = None;
                Ok((
                    accepted(),
                    self.enter_work(ResearchStep::Write).into_iter().collect(),
                ))
            }
            ResearchOperation::NoWebAccess { reason } => {
                if self.review.has_accepted_report() {
                    return Err("a report is already published; it stays as it is".to_owned());
                }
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
        parts.extend(self.enter_work(step));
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
        let limit = self.passage_limit;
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

    fn lead_answered(&mut self, answer: String) -> AfterAnswer {
        if let Some(text) = self.added_text.take_messages_or_close() {
            return AfterAnswer::Continue(text);
        }
        let next = if self.no_web_access.is_some() {
            AfterAnswer::Over { reported: true }
        } else {
            self.review.lead_answered(
                &answer,
                &self.question,
                &self.passages,
                self.limits.checks_at_once,
            )
        };
        self.final_answer = Some(answer).filter(|answer| !answer.trim().is_empty());
        if matches!(next, AfterAnswer::Continue(_)) && !self.review.repair_requested() {
            self.added_text.reopen();
        }
        next
    }

    fn enter_review(&mut self, next: &AfterAnswer) -> Option<ResearchPart> {
        match next {
            AfterAnswer::Check(_) => self.enter(ResearchStep::Check),
            AfterAnswer::Continue(_) if self.review.repair_requested() => {
                self.enter(ResearchStep::Repair)
            }
            AfterAnswer::Continue(_) | AfterAnswer::Over { .. } => None,
        }
    }

    fn enter_work(&mut self, step: ResearchStep) -> Option<ResearchPart> {
        matches!(self.step, ResearchStep::Research | ResearchStep::Write)
            .then(|| self.enter(step))
            .flatten()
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
