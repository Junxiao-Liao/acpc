use acpc_protocol::events::{Event, SessionEvent};

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::overlay_state::Overlay;
use std::time::Instant;

use crate::tui_app::state::{ToastKind, TranscriptItem, TuiState};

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
        } => {
            if state.session.harness != *harness_id {
                state.session.controls.commands.clear();
            }
            state.session.harness = harness_id.clone();
            if let Some(model) = model_id {
                state.session.controls.current_model = Some(model.clone());
            }
            state.flush_streaming();
            state.streaming.streaming_message_id = None;
            state.streaming.message_positions.clear();
            state.streaming.binding_start_index = state.streaming.transcript.len();
        }
        Event::HandoffCompiled {
            from_harness,
            to_harness,
            summarized,
        } => {
            let kind = if *summarized {
                t!(app::HANDOFF_KIND_SUMMARIZED)
            } else {
                t!(app::HANDOFF_KIND_DIGEST)
            };
            state.push_system(
                t!(
                    app::HANDOFF_SWITCHED,
                    from = from_harness,
                    to = to_harness,
                    kind = kind
                )
                .into_owned(),
            );
        }
        Event::PromptQueued { turn_id, text } => {
            if live {
                state.session.queued_count = state.session.queued_count.saturating_add(1);
                if state.session.active_turn.is_some() {
                    state.set_toast(t!(app::STEERING_INPUT).into_owned(), ToastKind::Info);
                    let index = state.streaming.transcript.len();
                    state
                        .streaming
                        .transcript
                        .push(TranscriptItem::User(text.clone()));
                    state.session.queued_prompt_rows.insert(*turn_id, index);
                    state.bump_transcript();
                }
            }
        }
        Event::PromptSubmitted {
            text,
            turn_id,
            source_turn_id,
            ..
        } => {
            state.flush_streaming();
            let already_rendered = source_turn_id
                .or(*turn_id)
                .and_then(|id| state.session.queued_prompt_rows.remove(&id))
                .is_some();
            if live {
                state.session.queued_count = state.session.queued_count.saturating_sub(1);
                state.session.active_turn = *turn_id;
                if state.session.turn_started_at.is_none() {
                    state.session.turn_started_at = Some(Instant::now());
                }
            }
            if !already_rendered {
                state
                    .streaming
                    .transcript
                    .push(TranscriptItem::User(text.clone()));
            }
            state.bump_transcript();
        }
        Event::AgentUpdate { update } => {
            state.session.controls.apply_session_update(update);
            crate::tui_app::state_updates::apply_agent_update(state, update);
        }
        Event::OrchestrationUpdate { session_id, update } => {
            crate::tui_app::state_updates::apply_orchestration_update(
                state, session_id, update, live,
            );
        }
        Event::PromptCancelRequested { .. } => {
            state.set_toast(t!(app::CANCELLING_TURN).into_owned(), ToastKind::Info);
        }
        Event::PromptCancelled { turn_id } => {
            if state.session.active_turn == Some(*turn_id) || state.session.active_turn.is_none() {
                state.flush_streaming();
                state.session.active_turn = None;
                state.session.turn_started_at = None;
            }
            state.push_system(t!(app::TURN_CANCELLED).into_owned());
        }
        Event::PromptFinished { turn_id } => {
            if turn_id.is_none_or(|id| state.session.active_turn == Some(id))
                && state.session.active_turn.is_some()
            {
                state.flush_streaming();
                state.session.active_turn = None;
                state.session.turn_started_at = None;
            }
        }
        Event::PromptFailed { turn_id, reason } => {
            let matches_turn = turn_id.is_none_or(|id| state.session.active_turn == Some(id));
            if matches_turn {
                state.flush_streaming();
                state.session.active_turn = None;
                state.session.turn_started_at = None;
                match reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(msg) => {
                        state.push_system(t!(app::TURN_FAILED_REASON, reason = msg).into_owned());
                    }
                    None => state.push_system(t!(app::TURN_FAILED).into_owned()),
                }
            }
        }
        Event::QueuedPromptDiscarded { turn_id } => {
            state.session.queued_count = state.session.queued_count.saturating_sub(1);
            if let Some(index) = state.session.queued_prompt_rows.remove(turn_id)
                && index < state.streaming.transcript.len()
            {
                state.streaming.transcript.remove(index);
                for row_index in state.session.queued_prompt_rows.values_mut() {
                    if *row_index > index {
                        *row_index -= 1;
                    }
                }
                state.bump_transcript();
            }
        }
        Event::PermissionRequested { card } => {
            if live {
                let was_empty = state.overlay.pending_permissions.is_empty();
                state.overlay.pending_permissions.push(card.clone());
                state.overlay.approval_selected = 0;
                state.overlay.approval_scroll = 0;
                if was_empty {
                    state.overlay.approval_shown_at = Some(Instant::now());
                }
                state.notifications.notice = t!(app::PERMISSION_APPROVAL_REQUIRED).into_owned();
                state.bump_transcript();
            }
        }
        Event::PermissionResolved { decision_id, .. }
        | Event::PermissionWithdrawn { decision_id } => {
            state
                .overlay
                .pending_permissions
                .retain(|card| card.decision_id != *decision_id);
            state.overlay.approval_selected = 0;
            state.overlay.approval_scroll = 0;
            state.overlay.approval_shown_at =
                (!state.overlay.pending_permissions.is_empty()).then(Instant::now);
            if state.overlay.pending_permissions.is_empty()
                && state.notifications.notice == t!(app::PERMISSION_APPROVAL_REQUIRED)
            {
                state.notifications.notice.clear();
            }
            state.bump_transcript();
        }
        Event::ElicitationRequested { card } => {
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
        Event::ElicitationResolved {
            decision_id,
            outcome,
            answers,
        } => {
            state
                .overlay
                .pending_forms
                .retain(|card| card.decision_id != *decision_id);
            if state.overlay.pending_forms.is_empty() {
                state.overlay.form_minimized = false;
            }
            if let Some(Overlay::Form(form)) = &state.overlay.overlay
                && form.decision_id == *decision_id
            {
                state.overlay.overlay = None;
            }
            if state.overlay.pending_forms.is_empty()
                && state.notifications.notice == t!(app::FORM_INPUT_REQUIRED)
            {
                state.notifications.notice.clear();
            }
            let message = state
                .overlay
                .form_cards
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| t!(app::FORM_FALLBACK).into_owned());
            let mut summary = match outcome {
                acpc_protocol::elicitation::FormOutcome::Accepted => {
                    t!(app::QA_SUMMARY, message = message).into_owned()
                }
                acpc_protocol::elicitation::FormOutcome::Declined => {
                    t!(app::FORM_DECLINED, message = message).into_owned()
                }
                acpc_protocol::elicitation::FormOutcome::Cancelled => {
                    t!(app::FORM_CANCELLED, message = message).into_owned()
                }
            };
            if let Some(answers) = answers {
                for answer in answers {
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
            }
            state.push_system(summary);
        }
    }
}
