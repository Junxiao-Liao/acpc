use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::orchestration::{AssignmentOutcomeStatus, CheckingAgent, ResearchPassage};
use futures_util::future::join_all;
use serde_json::{Value, json};

use super::instructions::check_task;
use super::review::AfterAnswer;
use super::seat::ResearchHandle;
use super::statements::Statement;
use crate::orchestration::answer::Answer;
use crate::orchestration::assignment::{WorkingTurn, launch_of};
use crate::orchestration::control::{ActiveContext, AssignmentLaunch, ControlShared};
use crate::orchestration::messages::complete_lines;
use crate::orchestration::operations::{PreparedAssignment, start_assignments};

const CHECK_LIMIT_SECS: u64 = 1800;
const TASK_LIMIT_BYTES: usize = 96 * 1024;
const FEWEST_STATEMENTS_FOR_A_TASK: usize = 10;
const REASON_LIMIT_BYTES: usize = 200;

pub(super) struct StatementToCheck {
    pub statement: Statement,
    pub passages: Vec<String>,
}

pub(super) struct CheckedStatement {
    pub about: StatementToCheck,
    pub supported: bool,
    pub reason: Option<String>,
}

pub(super) struct CheckTask {
    statements: Vec<StatementToCheck>,
    text: String,
}

#[derive(PartialEq, Eq)]
enum CheckAnswer {
    Yes,
    No(Option<String>),
    Unclear,
}

pub(super) fn check_tasks(
    statements: Vec<StatementToCheck>,
    saved: &[ResearchPassage],
    most_tasks: usize,
) -> Vec<CheckTask> {
    let share = statements
        .len()
        .div_ceil(most_tasks)
        .max(FEWEST_STATEMENTS_FOR_A_TASK);
    let mut waiting = statements.into_iter().peekable();
    let mut tasks = Vec::new();
    while waiting.peek().is_some() {
        let mut statements: Vec<_> = waiting.by_ref().take(share).collect();
        let mut text = task_text(&statements, saved);
        while text
            .as_ref()
            .is_some_and(|text| text.len() > TASK_LIMIT_BYTES)
            && statements.pop().is_some()
        {
            text = task_text(&statements, saved);
        }
        tasks.extend(text.map(|text| CheckTask { statements, text }));
    }
    tasks
}

fn task_text(statements: &[StatementToCheck], saved: &[ResearchPassage]) -> Option<String> {
    let passages: BTreeMap<&str, Value> = saved
        .iter()
        .filter(|passage| {
            statements
                .iter()
                .any(|statement| statement.passages.contains(&passage.id))
        })
        .map(|passage| {
            let shown = json!({"address": passage.url, "text": passage.excerpt});
            (passage.id.as_str(), shown)
        })
        .collect();
    let numbered: Vec<Value> = statements
        .iter()
        .zip(1..)
        .map(
            |(
                StatementToCheck {
                    statement,
                    passages,
                },
                number,
            )| {
                json!({
                    "number": number,
                    "context": statement.context,
                    "text": statement.text,
                    "rest": statement.rest,
                    "passages": passages,
                })
            },
        )
        .collect();
    check_task(&json!({"passages": passages, "statements": numbered}).to_string()).ok()
}

impl CheckTask {
    fn answered(self, answer: &str) -> Vec<CheckedStatement> {
        let mut answers = answers_in(answer);
        self.statements
            .into_iter()
            .zip(1..)
            .filter_map(|(about, number)| {
                let (supported, reason) = match answers.remove(&number)? {
                    CheckAnswer::Yes => (true, None),
                    CheckAnswer::No(reason) => (false, reason),
                    CheckAnswer::Unclear => return None,
                };
                Some(CheckedStatement {
                    about,
                    supported,
                    reason,
                })
            })
            .collect()
    }
}

fn answers_in(answer: &str) -> BTreeMap<usize, CheckAnswer> {
    let mut answers = BTreeMap::new();
    for (number, answer) in answer.lines().filter_map(answer_in_line) {
        let answer = match answers.remove(&number) {
            Some(other) if other != answer => CheckAnswer::Unclear,
            _ => answer,
        };
        answers.insert(number, answer);
    }
    answers
}

fn answer_in_line(line: &str) -> Option<(usize, CheckAnswer)> {
    let line = line.trim_start_matches(|ch: char| !ch.is_alphanumeric());
    let (number, rest) = line.split_at_checked(line.find(|ch: char| !ch.is_ascii_digit())?)?;
    let number = number.parse().ok()?;
    let rest = rest.trim_start_matches(|ch: char| !ch.is_alphanumeric());
    let word_end = rest.find(|ch: char| !ch.is_alphanumeric());
    let (word, reason) = rest.split_at_checked(word_end.unwrap_or(rest.len()))?;
    let reason = reason
        .trim_start_matches(|ch: char| !ch.is_alphanumeric())
        .trim_end();
    let reason = reason
        .get(..reason.floor_char_boundary(REASON_LIMIT_BYTES))
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned);
    let answer = match (word.to_ascii_lowercase().as_str(), reason) {
        ("yes", None) => CheckAnswer::Yes,
        ("no", reason) => CheckAnswer::No(reason),
        _ => CheckAnswer::Unclear,
    };
    Some((number, answer))
}

pub(crate) struct ResearchLead<'a> {
    pub run: &'a Arc<ControlShared>,
    pub active: &'a ActiveContext,
    pub turn: &'a WorkingTurn,
    pub harness_id: &'a str,
    pub model_id: Option<&'a str>,
}

impl ResearchLead<'_> {
    pub(crate) async fn answered(
        &self,
        research: &ResearchHandle,
        answer: Answer,
    ) -> anyhow::Result<ControlFlow<String, String>> {
        let mut next = research.lead_answered(&answer.text).await;
        if let AfterAnswer::Check(tasks) = next {
            self.turn.wait_for_children(false);
            tokio::select! {
                biased;
                _ = self.turn.cancellation.cancelled() => {
                    anyhow::bail!("orchestration turn cancelled")
                }
                () = self.check(research, tasks) => {}
            }
            next = research.check_over().await;
        }
        Ok(match next {
            AfterAnswer::Continue(prompt) => ControlFlow::Continue(prompt),
            AfterAnswer::Over { reported: true } => ControlFlow::Break(answer.text),
            AfterAnswer::Over { reported: false } | AfterAnswer::Check(_) => {
                ControlFlow::Break(answer.into_non_empty_text()?)
            }
        })
    }

    async fn check(&self, research: &ResearchHandle, tasks: Vec<CheckTask>) {
        let Some(launch) = self.choose_checker().await else {
            return;
        };
        let checked_by = CheckingAgent {
            harness: launch.harness_id.clone(),
            model: launch.model_id.clone(),
        };
        let assignments = tasks
            .iter()
            .zip(1..)
            .map(|(task, number)| {
                PreparedAssignment::new(
                    format!("citation-check-{number}"),
                    task.text.clone(),
                    CHECK_LIMIT_SECS,
                    launch.clone(),
                )
            })
            .collect();
        let started = match Box::pin(start_assignments(self.run, self.active, assignments)).await {
            Ok(started) => started.delegated,
            Err(error) => {
                crate::diagnostics::log_error(
                    "research",
                    "citation_check_not_started",
                    "the citations could not be checked".to_owned(),
                    &crate::diagnostics::LogFields::new().details(json!({"error": error})),
                );
                return;
            }
        };
        join_all(started.iter().zip(tasks).map(async |(checker, task)| {
            let outcome = self.run.outcome_of(&checker.handle).await;
            if outcome.status == AssignmentOutcomeStatus::Done {
                let checked = task.answered(complete_lines(&outcome.report));
                research.checked(checked, checked_by.clone()).await;
            }
        }))
        .await;
    }

    async fn choose_checker(&self) -> Option<AssignmentLaunch> {
        let config = &self.active.config;
        let candidates = join_all(config.active.worker.iter().map(async |candidate| {
            let launch = launch_of(self.active, candidate).await.ok()?;
            let availability = config.slots.availability_of(launch.counted_agent()).await;
            let unavailable_for = availability
                .cooling_down
                .map_or(Duration::ZERO, |cooling_down| cooling_down.left);
            Some((unavailable_for, candidate.intelligence, launch))
        }))
        .await;
        candidates
            .into_iter()
            .flatten()
            .min_by_key(|(unavailable_for, intelligence, launch)| {
                let other_harness = launch.harness_id != self.harness_id;
                let other_model =
                    launch.model_id.is_some() && launch.model_id.as_deref() != self.model_id;
                let preference = Reverse((other_harness, other_model, *intelligence));
                (*unavailable_for, preference)
            })
            .map(|(_, _, launch)| launch)
    }
}
