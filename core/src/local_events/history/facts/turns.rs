use super::{
    ACTIVE_PLAN_LIMIT, DECISION_LIMIT, Event, FormOutcome, HandoffDecision, HandoffError,
    HandoffFacts, HandoffPlanEntry, QuestionAnswerSummary, SessionEvent, Value, agent_text, clean,
    clean_limit, compact_text, push_bounded_item, push_bounded_vec,
};

impl HandoffFacts {
    pub(crate) fn apply(&mut self, record: &SessionEvent) {
        self.covered_head = self.covered_head.max(record.seq);
        match &record.event {
            Event::PromptSubmitted { text, .. } => {
                self.flush_agent();
                let text = clean(text);
                if self.objective.is_none() && !text.trim().is_empty() {
                    self.objective = Some(text.clone());
                }
                push_bounded_vec(&mut self.recent_user_requests, text);
            }
            Event::AgentUpdate { update } => self.apply_agent_update(update, None),
            Event::OrchestrationUpdate { update, .. } => {
                let tier = update.get("tier").and_then(Value::as_str);
                self.apply_agent_update(update, tier);
            }
            Event::ElicitationRequested { card, .. } => {
                let message = clean_limit(&card.message, 240);
                if !message.is_empty() {
                    self.pending_elicitations
                        .insert(card.decision_id.to_string(), message);
                }
            }
            Event::ElicitationResolved {
                decision_id,
                outcome,
                answers,
            } => {
                let prompt = self
                    .pending_elicitations
                    .remove(&decision_id.to_string())
                    .unwrap_or_default();
                let outcome = match outcome {
                    FormOutcome::Accepted => "accepted",
                    FormOutcome::Declined => "declined",
                    FormOutcome::Cancelled => "cancelled",
                }
                .to_owned();
                let answers = answers
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(clean_answer)
                    .filter(|answer| {
                        !answer.question.is_empty()
                            || !answer.answer.is_empty()
                            || answer.note.as_deref().is_some_and(|text| !text.is_empty())
                    })
                    .collect::<Vec<_>>();
                if !prompt.is_empty() || !answers.is_empty() {
                    push_bounded_item(
                        &mut self.decisions,
                        DECISION_LIMIT,
                        HandoffDecision {
                            prompt,
                            outcome,
                            answers,
                        },
                    );
                }
            }
            Event::PromptFinished { .. } | Event::PromptCancelled { .. } => self.flush_agent(),
            Event::PromptFailed { reason, .. } => {
                self.flush_agent();
                self.push_error(HandoffError {
                    source: "prompt".to_owned(),
                    kind: Some("prompt".to_owned()),
                    paths: Vec::new(),
                    error: compact_text(reason.as_deref().unwrap_or("failed"), 240),
                    origin: None,
                });
            }
            _ => {}
        }
    }

    pub(crate) fn flushed(mut self) -> Self {
        self.flush_agent();
        self.current_agent.clear();
        self
    }

    pub(super) fn flush_agent(&mut self) {
        if self.current_agent.is_empty() {
            return;
        }
        let text = clean(&self.current_agent);
        push_bounded_vec(&mut self.recent_agent_messages, text);
        self.current_agent.clear();
    }

    fn apply_agent_update(&mut self, update: &Value, tier: Option<&str>) {
        if tier.is_none() || tier == Some("lead") {
            match agent_text(update) {
                Some((text, true)) => {
                    self.flush_agent();
                    push_bounded_vec(&mut self.recent_agent_messages, clean(&text));
                }
                Some((text, false)) => {
                    let remaining = 800usize.saturating_sub(self.current_agent.len());
                    self.current_agent.extend(text.chars().take(remaining));
                }
                None => {}
            }
            if update.get("sessionUpdate").and_then(Value::as_str) == Some("plan_update") {
                self.apply_plan_update(update);
            }
        }
        let origin = update
            .get("worker_name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.apply_worker_message(update);
        self.apply_tool_update(update, origin.as_deref());
        self.apply_subagent_update(update);
    }

    fn apply_plan_update(&mut self, update: &Value) {
        let Some(plan) = update.get("plan") else {
            return;
        };
        let mut entries = plan
            .get("entries")
            .and_then(Value::as_array)
            .map_or_default(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let content = item
                            .get("content")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("text").and_then(Value::as_str))?;
                        let content = clean_limit(content, 300);
                        if content.is_empty() {
                            return None;
                        }
                        Some(HandoffPlanEntry {
                            status: item
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("pending")
                                .to_owned(),
                            content,
                        })
                    })
                    .collect::<Vec<_>>()
            });
        if entries.is_empty()
            && let Some(content) = plan.get("content").and_then(Value::as_str)
        {
            let content = clean_limit(content, 900);
            if !content.is_empty() {
                entries.push(HandoffPlanEntry {
                    status: "snapshot".to_owned(),
                    content,
                });
            }
        }
        crate::handoff::keep_unfinished_first(&mut entries, ACTIVE_PLAN_LIMIT);
        self.active_plan = entries;
    }
}

fn clean_answer(answer: &QuestionAnswerSummary) -> QuestionAnswerSummary {
    QuestionAnswerSummary {
        question: clean_limit(&answer.question, 160),
        answer: clean_limit(&answer.answer, 240),
        answer_label: None,
        note: answer
            .note
            .as_deref()
            .map(|note| clean_limit(note, 160))
            .filter(|note| !note.is_empty()),
    }
}
