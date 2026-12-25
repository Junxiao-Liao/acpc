use std::time::Instant;

use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::elicitation::{ElicitationCard, FormOutcome, QuestionAnswerSummary};
use acpc_protocol::events::{Event, SessionEvent};
use acpc_protocol::orchestration::ResearchEndReason;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::{app, research};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::research_runs::{apply_report_message, end_research_turn, start_research};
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
        Event::PermissionRequested { card } => {
            if live {
                request_permission(state, card);
            }
        }
        Event::PermissionResolved { decision_id, .. }
        | Event::PermissionWithdrawn { decision_id } => close_permission(state, *decision_id),
        Event::ElicitationRequested { card } => request_form(state, card, live),
        Event::ElicitationResolved {
            decision_id,
            outcome,
            answers,
        } => {
            close_form(state, *decision_id);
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

fn request_permission(state: &mut TuiState, card: &PermissionCard) {
    let was_empty = state.overlay.pending_permissions.is_empty();
    state.overlay.pending_permissions.push(card.clone());
    state.overlay.approval_selected = 0;
    state.overlay.approval_scroll = 0;
    if was_empty {
        state.overlay.approval_shown_at = Some(Instant::now());
    }
    state.bump_transcript();
}

fn close_permission(state: &mut TuiState, decision_id: Uuid) {
    state
        .overlay
        .pending_permissions
        .retain(|card| card.decision_id != decision_id);
    state.overlay.approval_selected = 0;
    state.overlay.approval_scroll = 0;
    state.overlay.approval_shown_at =
        (!state.overlay.pending_permissions.is_empty()).then(Instant::now);
    state.bump_transcript();
}

fn request_form(state: &mut TuiState, card: &ElicitationCard, live: bool) {
    state
        .overlay
        .form_cards
        .insert(card.decision_id, card.message.clone());
    if live {
        state.overlay.pending_forms.push(card.clone());
        state.overlay.form_minimized = false;
        state.notifications.notice = t!(app::FORM_INPUT_REQUIRED).into_owned();
    }
}

fn close_form(state: &mut TuiState, decision_id: Uuid) {
    state
        .overlay
        .pending_forms
        .retain(|card| card.decision_id != decision_id);
    if state.overlay.pending_forms.is_empty() {
        state.overlay.form_minimized = false;
    }
    if let Some(Overlay::Form(form)) = &state.overlay.overlay
        && form.decision_id == decision_id
    {
        state.overlay.overlay = None;
    }
    if state.overlay.pending_forms.is_empty()
        && state.notifications.notice == t!(app::FORM_INPUT_REQUIRED)
    {
        state.notifications.notice.clear();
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
        .form_cards
        .get(&decision_id)
        .cloned()
        .unwrap_or_else(|| t!(app::FORM_FALLBACK).into_owned());
    let mut summary = match outcome {
        FormOutcome::Accepted => t!(app::QA_SUMMARY, message = message),
        FormOutcome::Declined => t!(app::FORM_DECLINED, message = message),
        FormOutcome::Cancelled => t!(app::FORM_CANCELLED, message = message),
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
            summary.push_str(&t!(app::NOTE_SUFFIX, note = note.trim()));
        }
    }
    summary
}
