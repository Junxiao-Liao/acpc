use acpc_protocol::events::{Event, SessionEvent};

use crate::tui_app::overlay_state::Overlay;
use std::time::Instant;

use crate::tui_app::state::{ToastKind, TranscriptItem, TuiState};

pub fn apply_event_mode(state: &mut TuiState, record: &SessionEvent, live: bool) {
    if record.seq <= state.last_seq {
        return;
    }
    state.last_seq = record.seq;
    match &record.event {
        Event::SessionCreated => {}
        Event::HarnessBound {
            harness_id,
            model_id,
            ..
        } => {
            state.harness = harness_id.clone();
            if let Some(model) = model_id {
                state.controls.current_model = Some(model.clone());
            }
            state.flush_streaming();
            state.streaming_message_id = None;
            state.message_positions.clear();
            state.binding_start_index = state.transcript.len();
        }
        Event::HandoffCompiled {
            from_harness,
            to_harness,
            summarized,
        } => {
            let kind = if *summarized { "summarized" } else { "digest" };
            state.push_system(format!(
                "Switched {from_harness} → {to_harness} ({kind} handoff)"
            ));
        }
        Event::PromptQueued { turn_id, text } => {
            if live {
                state.queued_count = state.queued_count.saturating_add(1);
                if state.active_turn.is_some() {
                    state.set_toast("Steering input into the active turn...", ToastKind::Info);
                    let index = state.transcript.len();
                    state.transcript.push(TranscriptItem::User(text.clone()));
                    state.queued_prompt_rows.insert(*turn_id, index);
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
                .and_then(|id| state.queued_prompt_rows.remove(&id))
                .is_some();
            if live {
                state.queued_count = state.queued_count.saturating_sub(1);
                state.active_turn = *turn_id;
                if state.turn_started_at.is_none() {
                    state.turn_started_at = Some(Instant::now());
                }
            }
            if !already_rendered {
                state.transcript.push(TranscriptItem::User(text.clone()));
            }
            state.bump_transcript();
        }
        Event::AgentUpdate { update } => {
            state.controls.apply_session_update(update);
            crate::tui_app::state_updates::apply_agent_update(state, update);
        }
        Event::OrchestrationUpdate { session_id, update } => {
            crate::tui_app::state_updates::apply_orchestration_update(
                state, session_id, update, live,
            );
        }
        Event::PromptCancelRequested { .. } => {
            state.set_toast("Cancelling turn...", ToastKind::Info);
        }
        Event::PromptCancelled { turn_id } => {
            if state.active_turn == Some(*turn_id) || state.active_turn.is_none() {
                state.flush_streaming();
                state.active_turn = None;
                state.turn_started_at = None;
            }
            state.push_system("Turn cancelled.");
        }
        Event::PromptFinished { turn_id } => {
            if turn_id.is_none_or(|id| state.active_turn == Some(id)) && state.active_turn.is_some()
            {
                state.flush_streaming();
                state.active_turn = None;
                state.turn_started_at = None;
            }
        }
        Event::PromptFailed { turn_id, reason } => {
            let matches_turn = turn_id.is_none_or(|id| state.active_turn == Some(id));
            if matches_turn {
                state.flush_streaming();
                state.active_turn = None;
                state.turn_started_at = None;
                match reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(msg) => state.push_system(format!("Turn failed: {msg}")),
                    None => state.push_system("Turn failed."),
                }
            }
        }
        Event::QueuedPromptDiscarded { turn_id } => {
            state.queued_count = state.queued_count.saturating_sub(1);
            if let Some(index) = state.queued_prompt_rows.remove(turn_id)
                && index < state.transcript.len()
            {
                state.transcript.remove(index);
                for row_index in state.queued_prompt_rows.values_mut() {
                    if *row_index > index {
                        *row_index -= 1;
                    }
                }
                state.bump_transcript();
            }
        }
        Event::PermissionRequested { card } => {
            if live {
                let was_empty = state.pending_permissions.is_empty();
                state.pending_permissions.push(card.clone());
                state.approval_selected = 0;
                if was_empty {
                    state.approval_shown_at = Some(Instant::now());
                }
                state.notice = "Permission approval required.".to_owned();
                state.bump_transcript();
            }
        }
        Event::PermissionResolved { decision_id, .. }
        | Event::PermissionWithdrawn { decision_id } => {
            state
                .pending_permissions
                .retain(|card| card.decision_id != *decision_id);
            state.approval_selected = 0;
            state.approval_shown_at = (!state.pending_permissions.is_empty()).then(Instant::now);
            if state.pending_permissions.is_empty()
                && state.notice == "Permission approval required."
            {
                state.notice.clear();
            }
            state.bump_transcript();
        }
        Event::ElicitationRequested { card } => {
            state
                .form_cards
                .insert(card.decision_id, card.message.clone());
            if live {
                state.pending_forms.push(card.clone());
                state.form_minimized = false;
                state.notice = "Form input required (press Ctrl+F).".to_owned();
            }
        }
        Event::ElicitationResolved {
            decision_id,
            outcome,
            answers,
        } => {
            state
                .pending_forms
                .retain(|card| card.decision_id != *decision_id);
            if state.pending_forms.is_empty() {
                state.form_minimized = false;
            }
            if let Some(Overlay::Form(form)) = &state.overlay
                && form.decision_id == *decision_id
            {
                state.overlay = None;
            }
            if state.pending_forms.is_empty()
                && state.notice == "Form input required (press Ctrl+F)."
            {
                state.notice.clear();
            }
            let message = state
                .form_cards
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| "form".to_owned());
            let mut summary = match outcome {
                acpc_protocol::elicitation::FormOutcome::Accepted => {
                    format!("Q&A · {message}")
                }
                acpc_protocol::elicitation::FormOutcome::Declined => {
                    format!("Form declined · {message}")
                }
                acpc_protocol::elicitation::FormOutcome::Cancelled => {
                    format!("Form cancelled · {message}")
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
                        summary.push_str(&format!(" — note: {}", note.trim()));
                    }
                }
            }
            state.push_system(summary);
        }
    }
}
