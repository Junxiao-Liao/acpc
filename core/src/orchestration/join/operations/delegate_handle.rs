use std::collections::HashSet;

use super::board_membership::is_reserved_on_boards;
use super::delegate::PreparedAssignment;
use super::{ActiveContext, AssignmentEntry, ControlState, MAX_CHILDREN, normalize_worker};

pub(super) struct AssignmentReservation {
    pub handle: String,
    pub spawn_seq: u64,
    pub advance_spawn_seq: bool,
}

pub(super) fn check_claim_limits(
    state: &ControlState,
    active: &ActiveContext,
    prepared: &[PreparedAssignment],
) -> Result<(), String> {
    if state.active.as_ref().is_none_or(|current| {
        current.generation != active.generation || current.scope != active.scope
    }) {
        return Err("subagent delegation is not active for the current turn".to_owned());
    }
    if state.shutting_down {
        return Err("subagent control is shutting down".to_owned());
    }
    for item in prepared {
        if let Some(record) = item.resume_record.as_ref()
            && state
                .assignments
                .get(&record.handle)
                .is_some_and(AssignmentEntry::live)
        {
            return Err(format!(
                "child handle '{}' is still running and cannot be resumed",
                record.handle
            ));
        }
    }
    let live = state
        .assignments
        .values()
        .filter(|entry| {
            entry.parent_scope == active.scope
                && entry.generation == active.generation
                && entry.live()
        })
        .count();
    let research = active.led_research().map(|research| research.limits);
    if research.is_some_and(|limits| limits.one_agent()) {
        return Err("this research has no workers; research the question yourself".to_owned());
    }
    let at_once = research.map_or(MAX_CHILDREN, |limits| limits.workers_at_once);
    if live + prepared.len() > at_once {
        return Err(format!(
            "active child limit reached ({live}/{at_once}); wait for running children to finish or cancel an unneeded child before delegating more"
        ));
    }
    if let Some(in_total) = research.map(|limits| limits.workers_in_total)
        && state.next_spawn_seq + prepared.len() as u64 > in_total as u64
    {
        return Err(format!(
            "worker limit of this research reached ({}/{in_total}); continue with the results you have",
            state.next_spawn_seq
        ));
    }
    Ok(())
}

pub(super) async fn assignment_handle(
    active: &ActiveContext,
    known_handles: &HashSet<String>,
    reserved_handles: &HashSet<String>,
    item: &PreparedAssignment,
    spawn_seq: u64,
) -> Result<String, String> {
    if let Some(record) = item.resume_record.as_ref() {
        return Ok(record.handle.clone());
    }
    let base = item
        .requested_label
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(normalize_worker);
    let mut suffix = match base {
        Some(_) => 1u64,
        None => spawn_seq.max(1),
    };
    loop {
        let candidate = match &base {
            Some(slug) if suffix == 1 => slug.clone(),
            Some(slug) => format!("{slug}-{suffix}"),
            None => format!("worker-{suffix}"),
        };
        let taken = (item.board.is_some() && is_reserved_on_boards(&candidate))
            || known_handles.contains(&candidate)
            || reserved_handles.contains(&candidate)
            || active
                .config
                .store
                .subagent_handle_exists(&candidate)
                .await
                .map_err(|_| "subagent assignment ledger unavailable".to_owned())?;
        if !taken {
            return Ok(candidate);
        }
        suffix = suffix
            .checked_add(1)
            .ok_or_else(|| "unable to allocate a unique subagent handle".to_owned())?;
    }
}
