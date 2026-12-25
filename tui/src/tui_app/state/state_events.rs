use std::time::Instant;

use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use acpc_protocol::elicitation::{ElicitationCard, FormOutcome, QuestionAnswerSummary};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::ResearchEndReason;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::{app, approvals, forms, research};
use crate::tui_app::research_runs::{apply_report_message, end_research_turn, start_research};
use crate::tui_app::state::overlay::DecisionSubject;
use crate::tui_app::state::{ToastKind, TranscriptItem, TuiState};
use crate::tui_app::state_updates::{apply_agent_update, apply_orchestration_update};

const INTERRUPTED_BY_CRASH: &str = "interrupted_by_crash";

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
                count_queued_prompt(state, *turn_id, text, research.is_some());
            }
        }
        Event::PromptSubmitted {
            text,
            turn_id,
            source_turn_id,
            steered,
            research,
        } => {
            state.flush_streaming();
            let queued_row = source_turn_id
                .or(*turn_id)
                .and_then(|id| state.session.queued_prompt_rows.remove(&id));
            if live && *steered && state.research_is_active() {
                state.set_toast(t!(research::TEXT_ADDED).into_owned(), ToastKind::Info);
            }
            if live {
                start_turn(state, *turn_id);
            }
            if queued_row.is_none() || !*steered {
                if let Some(row) = queued_row {
                    state.remove_transcript_item(row);
                }
                push_user_prompt(state, text);
            }
            if let Some(turn_id) = turn_id.filter(|_| research.is_some()) {
                start_research(state, turn_id, live);
            }
            if !*steered {
                move_waiting_prompts_to_the_end(state);
            }
            state.bump_transcript();
        }
        Event::AgentUpdate { update } => {
            state.session.controls.apply_session_update(update);
            if !apply_report_message(state, update) {
                apply_agent_update(state, update);
            }
        }
        Event::OrchestrationUpdate { session_id, update } => {
            apply_orchestration_update(state, session_id, update, live);
        }
        Event::PromptCancelRequested { .. } => {
            state.set_toast(t!(app::CANCELLING_TURN).into_owned(), ToastKind::Info);
        }
        Event::PromptCancelled { turn_id } => cancel_turn(state, *turn_id),
        Event::PromptFinished { turn_id } => finish_turn(state, *turn_id),
        Event::PromptFailed { turn_id, reason } => fail_turn(state, *turn_id, reason.as_deref()),
        Event::QueuedPromptDiscarded { turn_id } => discard_queued_prompt(state, *turn_id),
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
    state.session.harness = harness_id.to_owned();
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
    state.push_system(t!(app::HANDOFF_SWITCHED, from = from, to = to, kind = kind).into_owned());
}

fn push_user_prompt(state: &mut TuiState, text: &str) {
    state
        .streaming
        .transcript
        .push(TranscriptItem::User(text.to_owned()));
}

fn count_queued_prompt(state: &mut TuiState, turn_id: Uuid, text: &str, is_research: bool) {
    let others_wait = state.session.queued_count > 0;
    state.session.queued_count = state.session.queued_count.saturating_add(1);
    if state.session.active_turn.is_some() {
        let message = if is_research || others_wait || state.research_is_active() {
            t!(app::PROMPT_WAITS)
        } else {
            t!(app::STEERING_INPUT)
        };
        state.set_toast(message.into_owned(), ToastKind::Info);
        let index = state.streaming.transcript.len();
        push_user_prompt(state, text);
        state.session.queued_prompt_rows.insert(turn_id, index);
        state.bump_transcript();
    }
}

fn move_waiting_prompts_to_the_end(state: &mut TuiState) {
    let mut waiting: Vec<_> = state
        .session
        .queued_prompt_rows
        .iter()
        .map(|(turn_id, row)| (*row, *turn_id))
        .collect();
    waiting.sort_unstable();
    for (_, turn_id) in waiting {
        let row = state.session.queued_prompt_rows.get(&turn_id).copied();
        if let Some(prompt) = row.and_then(|row| state.remove_transcript_item(row)) {
            let last = state.streaming.transcript.len();
            state.session.queued_prompt_rows.insert(turn_id, last);
            state.streaming.transcript.push(prompt);
        }
    }
}

fn discard_queued_prompt(state: &mut TuiState, turn_id: Uuid) {
    state.session.queued_count = state.session.queued_count.saturating_sub(1);
    if let Some(index) = state.session.queued_prompt_rows.remove(&turn_id) {
        state.remove_transcript_item(index);
    }
}

fn start_turn(state: &mut TuiState, turn_id: Option<Uuid>) {
    state.session.queued_count = state.session.queued_count.saturating_sub(1);
    state.session.active_turn = turn_id;
    if state.session.turn_started_at.is_none() {
        state.session.turn_started_at = Some(Instant::now());
    }
}

fn clear_active_turn(state: &mut TuiState) {
    state.flush_streaming();
    state.session.active_turn = None;
    state.session.turn_started_at = None;
}

fn cancel_turn(state: &mut TuiState, turn_id: Uuid) {
    if state.session.active_turn.is_none_or(|id| id == turn_id) {
        clear_active_turn(state);
    }
    if !end_research_turn(state, Some(turn_id), ResearchEndReason::Stopped, None) {
        state.push_system(t!(app::TURN_CANCELLED).into_owned());
    }
}

fn finish_turn(state: &mut TuiState, turn_id: Option<Uuid>) {
    if turn_id.is_none_or(|id| state.session.active_turn == Some(id))
        && state.session.active_turn.is_some()
    {
        clear_active_turn(state);
    }
}

fn fail_turn(state: &mut TuiState, turn_id: Option<Uuid>, reason: Option<&str>) {
    let ends_active_turn = turn_id
        .zip(state.session.active_turn)
        .is_none_or(|(failed, active)| failed == active);
    if ends_active_turn {
        clear_active_turn(state);
    }
    let message = turn_failure_message(reason);
    let failed = ResearchEndReason::Failed;
    if end_research_turn(state, turn_id, failed, Some(message.clone())) {
        return;
    }
    if reason.is_some_and(|reason| state.last_row_is_system(reason)) {
        state.remove_transcript_item(state.streaming.transcript.len().saturating_sub(1));
    }
    state.push_system(message);
}

fn turn_failure_message(reason: Option<&str>) -> String {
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
    state
        .overlay
        .decision_subjects
        .insert(card.decision_id, subject);
    if live {
        state.overlay.approvals.add(card.clone());
        state.bump_transcript();
    }
}

fn close_permission(state: &mut TuiState, decision_id: Uuid) {
    state.overlay.approvals.remove(decision_id);
    state.bump_transcript();
}

fn approval_record(state: &TuiState, decision_id: Uuid, decision: PermissionDecision) -> String {
    let subject = state.overlay.decision_subjects.get(&decision_id);
    let answer = match decision {
        PermissionDecision::Approve => t!(approvals::RECORD_ALLOWED_ONCE),
        PermissionDecision::AlwaysThisSession
            if subject.is_some_and(|subject| subject.web_for_research) =>
        {
            t!(approvals::RECORD_WEB_FOR_RESEARCH)
        }
        PermissionDecision::AlwaysThisSession => t!(approvals::RECORD_ALWAYS_ALLOWED),
        PermissionDecision::Deny => t!(approvals::RECORD_DENIED),
        PermissionDecision::Cancel => t!(approvals::RECORD_CANCELLED),
    };
    match subject {
        Some(subject) => format!("{answer} · {}", subject.text),
        None => answer.into_owned(),
    }
}

fn request_form(state: &mut TuiState, card: &ElicitationCard, live: bool) {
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
    let mut summary = match outcome {
        FormOutcome::Accepted => t!(forms::RECORD_ANSWERED, message = message),
        FormOutcome::Declined => t!(forms::RECORD_DECLINED, message = message),
        FormOutcome::Cancelled => t!(forms::RECORD_CANCELLED, message = message),
    }
    .into_owned();
    for answer in answers.unwrap_or_default() {
        let first = answer.answer.lines().next().unwrap_or("").trim();
        if first.is_empty() {
            continue;
        }
        summary.push_str(&format!("\n  {}: {first}", answer.question));
        if let Some(note) = &answer.note
            && !note.trim().is_empty()
        {
            summary.push_str(&t!(forms::RECORD_NOTE, note = note.trim()));
        }
    }
    summary
}
