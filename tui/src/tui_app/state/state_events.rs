use std::borrow::Cow;

use std::time::Instant;

use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use acpc_protocol::elicitation::{ElicitationCard, FormOutcome, QuestionAnswerSummary};
use acpc_protocol::events::{Event, NextTurnSettings, SessionEvent};
use acpc_protocol::orchestration::ResearchEndReason;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::{app, approvals, forms};
use crate::tui_app::research_runs::{apply_report_message, end_research_turn, start_research};
use crate::tui_app::state::overlay::DecisionSubject;
use crate::tui_app::state::session::WaitingPrompt;
use crate::tui_app::state::{TranscriptItem, TuiState};
use crate::tui_app::state_updates::{
    apply_agent_update, apply_orchestration_update, stop_running_tools,
};
use crate::tui_app::worker_display::is_asked_by;

const INTERRUPTED_BY_CRASH: &str = "interrupted_by_crash";
const END_OF_SENTENCE: [char; 7] = ['?', '!', '.', ':', '？', '！', '。'];

impl TuiState {
    pub(crate) fn apply_new_events(&mut self, events: &[SessionEvent]) {
        for event in events {
            self.session.session_history.remember_live(event);
            self.apply_event(event);
        }
    }
}

pub(crate) fn apply_event_mode(state: &mut TuiState, record: &SessionEvent, live: bool) {
    if record.seq <= state.session.last_seq {
        return;
    }
    state.session.last_seq = record.seq;
    match &record.event {
        Event::SessionCreated => {}
        Event::HarnessBound {
            harness_id,
            model_id,
            ..
        } => bind_harness(state, harness_id, model_id.as_deref()),
        Event::HandoffCompiled {
            from_harness,
            to_harness,
            summarized,
        } => announce_handoff(state, from_harness, to_harness, *summarized),
        Event::PromptQueued {
            turn_id,
            text,
            research,
        } => {
            if live {
                state.session.waiting_prompts.push(WaitingPrompt {
                    turn_id: *turn_id,
                    text: text.clone(),
                    research: research.clone(),
                });
                state.bump_transcript();
            }
        }
        Event::PromptSubmitted {
            text,
            turn_id,
            source_turn_id,
            research,
            ..
        } => {
            state.flush_streaming();
            if let Some(submitted) = source_turn_id.or(*turn_id) {
                forget_waiting_prompt(state, submitted);
            }
            if live {
                start_turn(state, *turn_id);
            }
            state.push_row(TranscriptItem::User(text.clone()));
            if let Some(turn_id) = turn_id.filter(|_| research.is_some()) {
                start_research(state, turn_id, live);
            }
        }
        Event::AgentUpdate { update } => {
            state.session.controls.apply_session_update(update);
            if let Some(next_turn) = NextTurnSettings::from_update(update) {
                state.session.next_turn = next_turn;
            }
            if !apply_report_message(state, update) {
                apply_agent_update(state, update);
            }
        }
        Event::OrchestrationUpdate { session_id, update } => {
            apply_orchestration_update(state, session_id, update, live);
        }
        Event::PromptCancelRequested { .. } => {
            state.session.cancelling_turn = live;
        }
        Event::PromptCancelled { turn_id } => cancel_turn(state, *turn_id),
        Event::PromptFinished { turn_id } => finish_turn(state, *turn_id),
        Event::PromptFailed { turn_id, reason } => fail_turn(state, *turn_id, reason.as_deref()),
        Event::QueuedPromptDiscarded { .. } => {
            if live {
                state.return_waiting_prompts();
            }
        }
        Event::PermissionRequested { card } => request_permission(state, card, live),
        Event::PermissionResolved {
            decision_id,
            decision,
            answered_by_user,
        } => {
            close_permission(state, *decision_id);
            if *answered_by_user {
                let record = approval_record(state, *decision_id, *decision);
                state.push_system(record);
            }
        }
        Event::PermissionWithdrawn { decision_id } => close_permission(state, *decision_id),
        Event::ElicitationRequested { card } => request_form(state, card, live),
        Event::ElicitationResolved {
            decision_id,
            outcome,
            answers,
        } => {
            state.overlay.close_form(*decision_id);
            let summary = form_summary(state, *decision_id, outcome, answers.as_deref());
            state.push_system(summary);
        }
    }
}

fn bind_harness(state: &mut TuiState, harness_id: &str, model_id: Option<&str>) {
    if state.session.harness != harness_id {
        state.session.controls.commands.clear();
    }
    harness_id.clone_into(&mut state.session.harness);
    if let Some(model) = model_id {
        state.session.controls.current_model = Some(model.to_owned());
    }
    state.flush_streaming();
    state.streaming.streaming_message_id = None;
    state.streaming.message_positions.clear();
    state.streaming.binding_start_index = state.streaming.transcript.len();
}

fn announce_handoff(state: &mut TuiState, from: &str, to: &str, summarized: bool) {
    let kind = if summarized {
        t!(app::HANDOFF_KIND_SUMMARIZED)
    } else {
        t!(app::HANDOFF_KIND_DIGEST)
    };
    let text = if from == to {
        t!(app::HANDOFF_SAME_HARNESS, harness = to, kind = kind)
    } else {
        t!(app::HANDOFF_SWITCHED, from = from, to = to, kind = kind)
    };
    state.push_system(text.into_owned());
}

fn forget_waiting_prompt(state: &mut TuiState, turn_id: Uuid) {
    state
        .session
        .waiting_prompts
        .retain(|waiting| waiting.turn_id != turn_id);
    state.bump_transcript();
}

fn start_turn(state: &mut TuiState, turn_id: Option<Uuid>) {
    state.session.active_turn = turn_id;
    if state.session.turn_started_at.is_none() {
        state.session.turn_started_at = Some(Instant::now());
    }
}

fn ends_active_turn(state: &TuiState, ended: Option<Uuid>) -> bool {
    ended
        .zip(state.session.active_turn)
        .is_none_or(|(ended, active)| ended == active)
}

fn clear_active_turn(state: &mut TuiState) {
    state.flush_streaming();
    state.session.active_turn = None;
    state.session.turn_started_at = None;
    state.session.cancelling_turn = false;
}

fn cancel_turn(state: &mut TuiState, turn_id: Uuid) {
    if ends_active_turn(state, Some(turn_id)) {
        clear_active_turn(state);
        stop_running_tools(state);
    }
    if !end_research_turn(state, Some(turn_id), ResearchEndReason::Stopped, None) {
        state.push_system(t!(app::TURN_CANCELLED).into_owned());
    }
}

fn finish_turn(state: &mut TuiState, turn_id: Option<Uuid>) {
    if !ends_active_turn(state, turn_id) {
        return;
    }
    clear_active_turn(state);
    if matches!(
        state.streaming.transcript.last(),
        Some(TranscriptItem::User { .. })
    ) {
        state.push_system(t!(app::TURN_WITHOUT_ANSWER).into_owned());
    }
}

fn fail_turn(state: &mut TuiState, turn_id: Option<Uuid>, reason: Option<&str>) {
    if ends_active_turn(state, turn_id) {
        clear_active_turn(state);
        stop_running_tools(state);
    }
    let message = turn_failure_message(reason);
    let failed = ResearchEndReason::Failed;
    if end_research_turn(state, turn_id, failed, Some(message.clone())) {
        return;
    }
    if reason.is_some_and(|reason| state.last_row_says(reason)) {
        state.remove_transcript_item(state.streaming.transcript.len().saturating_sub(1));
    }
    state.push_error(message);
}

pub(crate) fn turn_failure_message(reason: Option<&str>) -> String {
    match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(INTERRUPTED_BY_CRASH) => t!(app::TURN_INTERRUPTED),
        Some(reason) => t!(app::TURN_FAILED_REASON, reason = reason),
        None => t!(app::TURN_FAILED),
    }
    .into_owned()
}

fn request_permission(state: &mut TuiState, card: &PermissionCard, live: bool) {
    let text = card
        .origin
        .iter()
        .cloned()
        .chain(std::iter::once(card.summary()))
        .collect::<Vec<_>>()
        .join(" · ");
    let subject = DecisionSubject {
        text,
        web_for_research: card.web_for_research,
    };
    end_message_of_lead(state, card);
    state
        .overlay
        .decision_subjects
        .insert(card.decision_id, subject);
    if live {
        state.overlay.approvals.add(card.clone());
        state.bump_transcript();
    }
}

fn end_message_of_lead(state: &mut TuiState, card: &PermissionCard) {
    let mut workers = state.streaming.workers.values();
    if !workers.any(|node| is_asked_by(card, node)) {
        state.flush_streaming();
    }
}

fn close_permission(state: &mut TuiState, decision_id: Uuid) {
    state.overlay.approvals.remove(decision_id);
    state.bump_transcript();
}

fn approval_record(state: &TuiState, decision_id: Uuid, decision: PermissionDecision) -> String {
    let subject = state.overlay.decision_subjects.get(&decision_id);
    let answer = decision_text(
        decision,
        subject.is_some_and(|subject| subject.web_for_research),
    );
    match subject {
        Some(subject) => format!("{answer} · {}", subject.text),
        None => answer.into_owned(),
    }
}

pub(crate) fn decision_text(
    decision: PermissionDecision,
    web_for_research: bool,
) -> Cow<'static, str> {
    match decision {
        PermissionDecision::Approve => t!(approvals::RECORD_ALLOWED_ONCE),
        PermissionDecision::AlwaysThisSession if web_for_research => {
            t!(approvals::RECORD_WEB_FOR_RESEARCH)
        }
        PermissionDecision::AlwaysThisSession => t!(approvals::RECORD_ALWAYS_ALLOWED),
        PermissionDecision::Deny => t!(approvals::RECORD_DENIED),
        PermissionDecision::Cancel => t!(approvals::RECORD_CANCELLED),
    }
}

fn request_form(state: &mut TuiState, card: &ElicitationCard, live: bool) {
    state.flush_streaming();
    let subject = DecisionSubject {
        text: card.message.clone(),
        web_for_research: false,
    };
    state
        .overlay
        .decision_subjects
        .insert(card.decision_id, subject);
    if live {
        state.overlay.pending_forms.push(card.clone());
        state.overlay.form_minimized = !state.composer.editor.is_empty();
    }
}

fn form_summary(
    state: &TuiState,
    decision_id: Uuid,
    outcome: &FormOutcome,
    answers: Option<&[QuestionAnswerSummary]>,
) -> String {
    let message = state
        .overlay
        .decision_subjects
        .get(&decision_id)
        .map_or_else(
            || t!(forms::RECORD_WITHOUT_MESSAGE).into_owned(),
            |subject| subject.text.clone(),
        );
    let mut summary = form_outcome_text(outcome, &message);
    for answer in answers.unwrap_or_default() {
        let shown = answer.answer_label.as_ref().unwrap_or(&answer.answer);
        let shown = shown.trim().lines().collect::<Vec<_>>().join("\n    ");
        if shown.is_empty() {
            continue;
        }
        let question = answer.question.trim_end();
        let colon = if question.ends_with(END_OF_SENTENCE) {
            ""
        } else {
            ":"
        };
        summary.push_str(&format!("\n  {question}{colon} {shown}"));
        if let Some(note) = &answer.note
            && !note.trim().is_empty()
        {
            summary.push_str(&t!(forms::RECORD_NOTE, note = note.trim()));
        }
    }
    summary
}

pub(crate) fn form_outcome_text(outcome: &FormOutcome, message: &str) -> String {
    match outcome {
        FormOutcome::Accepted => t!(forms::RECORD_ANSWERED, message = message),
        FormOutcome::Declined => t!(forms::RECORD_DECLINED, message = message),
        FormOutcome::Cancelled => t!(forms::RECORD_CANCELLED, message = message),
    }
    .into_owned()
}
