use std::collections::BTreeMap;
use std::time::SystemTime;

use acpc_protocol::orchestration::{
    AssignmentLifecycle, AssignmentOutcomeStatus, SubagentDescriptor, SubagentOutcome,
    SubagentReview, SubagentReviewKind,
};
use uuid::Uuid;

use crate::failure::milliseconds;
use crate::orchestration::assignment::WorkingTurn;
use crate::orchestration::control::{JoinSnapshot, SubagentControl};
use crate::prompts;
use crate::research::AddedText;
use crate::session::{PromptSteering, SteerOutcome};
use crate::turn_queue::Cancellation;

#[derive(Default)]
pub(crate) struct JoinProgress {
    delivered_reviews: BTreeMap<String, u64>,
    stalled_reviews: usize,
    debounce_until: Option<tokio::time::Instant>,
}

pub(crate) struct ContinuationContext<'a> {
    pub control: &'a SubagentControl,
    pub scope: &'a str,
    pub generation: Uuid,
    pub progress: &'a mut JoinProgress,
    pub cancellation: &'a Cancellation,
    pub turn: Option<&'a WorkingTurn>,
    pub steering: Option<&'a mut PromptSteering>,
}

pub(crate) async fn continuation_prompt(
    control: &SubagentControl,
    scope: &str,
    generation: Uuid,
    progress: &mut JoinProgress,
    cancellation: &Cancellation,
    turn: Option<&WorkingTurn>,
) -> anyhow::Result<Option<String>> {
    continuation_prompt_with_steering(ContinuationContext {
        control,
        scope,
        generation,
        progress,
        cancellation,
        turn,
        steering: None,
    })
    .await
}

async fn take_pending_input(
    added_text: Option<&AddedText>,
    steering: &mut Option<&mut PromptSteering>,
) -> Option<String> {
    if let Some(added_text) = added_text
        && let Some(text) = added_text.take().await
    {
        return Some(text);
    }
    if let Some(pipe) = steering.as_deref_mut()
        && let Ok(text) = pipe.requests.try_recv()
    {
        let _ = pipe.outcomes.send(SteerOutcome::Accepted(text.clone()));
        return Some(format_added(added_text, &text));
    }
    None
}

fn format_added(added_text: Option<&AddedText>, text: &str) -> String {
    added_text.map_or_else(|| text.to_owned(), |added| added.format(text))
}

async fn next_snapshot_prompt(
    context: &mut ContinuationContext<'_>,
    shared: &std::sync::Arc<crate::orchestration::control::ControlShared>,
    state: &crate::orchestration::control::JoinState,
    notified: &mut std::pin::Pin<&mut tokio::sync::futures::Notified<'_>>,
) -> anyhow::Result<Option<String>> {
    let new_review = state.review_revisions.iter().any(|(ticket, revision)| {
        context
            .progress
            .delivered_reviews
            .get(ticket)
            .is_none_or(|delivered| revision > delivered)
    });
    let resolved_review = context
        .progress
        .delivered_reviews
        .keys()
        .any(|ticket| !state.review_revisions.contains_key(ticket));
    if resolved_review {
        context
            .progress
            .delivered_reviews
            .retain(|ticket, _| state.review_revisions.contains_key(ticket));
    }
    if state.outcomes > 0 || new_review {
        context.progress.stalled_reviews = 0;
        if state.outcomes > 0 && state.reviews == 0 && state.live > 0 {
            let now = tokio::time::Instant::now();
            let deadline = *context
                .progress
                .debounce_until
                .get_or_insert_with(|| now + std::time::Duration::from_millis(75));
            if deadline > now {
                tokio::select! {
                    _ = context.cancellation.cancelled() => anyhow::bail!("orchestration turn cancelled"),
                    _ = tokio::time::sleep_until(deadline) => {}
                    _ = notified.as_mut() => {}
                }
                return Ok(None);
            }
        }
        context.progress.debounce_until = None;
        let snapshot = context
            .control
            .take_join_snapshot(context.scope, context.generation)
            .await;
        if snapshot.empty() {
            return Ok(None);
        }
        for review in &snapshot.reviews {
            context
                .progress
                .delivered_reviews
                .insert(review.ticket.clone(), review.revision);
        }
        let posts = shared.new_board_posts_for_lead().await;
        return wakeup_prompt(&snapshot, posts).map(Some);
    }
    context.progress.debounce_until = None;
    if state.reviews > 0 {
        if resolved_review {
            context.progress.stalled_reviews = 0;
        } else {
            context.progress.stalled_reviews += 1;
            if context.progress.stalled_reviews == 1 {
                let snapshot = context
                    .control
                    .take_join_snapshot(context.scope, context.generation)
                    .await;
                if !snapshot.reviews.is_empty() {
                    return stalled_prompt(&snapshot).map(Some);
                }
            } else {
                context.progress.stalled_reviews = 0;
                Box::pin(
                    crate::orchestration::review_escalation::escalate_stalled_reviews(
                        shared,
                        context.scope,
                        context.generation,
                    ),
                )
                .await;
            }
        }
    } else {
        context.progress.stalled_reviews = 0;
    }
    Ok(None)
}

pub(crate) async fn continuation_prompt_with_steering(
    mut context: ContinuationContext<'_>,
) -> anyhow::Result<Option<String>> {
    let shared = context.control.shared();
    let added_text = shared.added_text();
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(text) = take_pending_input(added_text.as_deref(), &mut context.steering).await {
            return Ok(Some(text));
        }
        let Some(state) = shared
            .peek_join_state(context.scope, context.generation)
            .await
        else {
            return Ok(None);
        };
        if let Some(prompt) =
            next_snapshot_prompt(&mut context, &shared, &state, &mut notified).await?
        {
            return Ok(Some(prompt));
        }
        if state.outcomes > 0
            || state.review_revisions.iter().any(|(ticket, revision)| {
                context
                    .progress
                    .delivered_reviews
                    .get(ticket)
                    .is_none_or(|delivered| revision > delivered)
            })
        {
            continue;
        }
        if let Some(turn) = context.turn {
            turn.wait_for_children(state.queued == state.live);
        }
        if let Some(text) = wait_for_change(
            notified,
            added_text.as_deref(),
            &mut context.steering,
            context.cancellation,
        )
        .await?
        {
            return Ok(Some(format_added(added_text.as_deref(), &text)));
        }
    }
}

async fn wait_for_change(
    changed: impl Future<Output = ()>,
    added_text: Option<&AddedText>,
    steering: &mut Option<&mut PromptSteering>,
    cancellation: &Cancellation,
) -> anyhow::Result<Option<String>> {
    tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("orchestration turn cancelled"),
        _ = changed => Ok(None),
        _ = arrival_of(added_text) => Ok(None),
        steered = next_steered(steering) => Ok(steered),
    }
}

async fn next_steered(steering: &mut Option<&mut PromptSteering>) -> Option<String> {
    match steering.as_deref_mut() {
        Some(pipe) => {
            let Some(text) = pipe.requests.recv().await else {
                *steering = None;
                return std::future::pending().await;
            };
            let _ = pipe.outcomes.send(SteerOutcome::Accepted(text.clone()));
            Some(text)
        }
        None => std::future::pending().await,
    }
}

async fn arrival_of(added_text: Option<&AddedText>) {
    match added_text {
        Some(added_text) => added_text.arrived().await,
        None => std::future::pending().await,
    }
}

fn join_sections(snapshot: &JoinSnapshot) -> anyhow::Result<String> {
    let mut sections = Vec::new();
    if !snapshot.results.is_empty() {
        let items = snapshot
            .results
            .iter()
            .map(format_outcome)
            .collect::<Vec<_>>()
            .join("\n\n");
        sections.push(
            prompts::render(
                "delegation/join_outcomes_section.md",
                prompts::JOIN_OUTCOMES_SECTION,
                &[("items", &items)],
            )?
            .trim_end()
            .to_owned(),
        );
    }
    if !snapshot.reviews.is_empty() {
        let items = snapshot
            .reviews
            .iter()
            .map(format_review)
            .collect::<anyhow::Result<Vec<_>>>()?
            .join("\n\n");
        sections.push(
            prompts::render(
                "delegation/join_reviews_section.md",
                prompts::JOIN_REVIEWS_SECTION,
                &[("items", &items)],
            )?
            .trim_end()
            .to_owned(),
        );
    }
    if !snapshot.live.is_empty() {
        let items = snapshot
            .live
            .iter()
            .map(format_running)
            .collect::<Vec<_>>()
            .join("\n");
        sections.push(
            prompts::render(
                "delegation/join_running_section.md",
                prompts::JOIN_RUNNING_SECTION,
                &[("items", &items)],
            )?
            .trim_end()
            .to_owned(),
        );
    }
    Ok(sections.join("\n\n"))
}

fn format_outcome(outcome: &SubagentOutcome) -> String {
    let status = match outcome.status {
        AssignmentOutcomeStatus::Done => "done",
        AssignmentOutcomeStatus::Failed => "failed",
        AssignmentOutcomeStatus::Cancelled => "cancelled",
    };
    let mut meta = vec![status.to_owned()];
    if let Some(candidate) = outcome.candidate.as_deref() {
        meta.push(match outcome.moved_from.as_deref() {
            Some(previous) => format!("{candidate}, moved from {previous}"),
            None => candidate.to_owned(),
        });
    }
    meta.push(format_duration(outcome.elapsed_ms));
    if let Some(failure_kind) = outcome.failure_kind {
        meta.push(match outcome.retry_at_ms.and_then(minutes_until) {
            Some(minutes) => format!("{}, retry in {minutes}m", failure_kind.as_str()),
            None => failure_kind.as_str().to_owned(),
        });
    }
    if outcome.resumable {
        meta.push("resumable".to_owned());
    }
    let label = if outcome.label != outcome.handle {
        format!(" — {}", outcome.label)
    } else {
        String::new()
    };
    let mut out = format!("### `{}`{label} ({})", outcome.handle, meta.join(" · "));
    if outcome.resumable
        && let Some(instruction) = outcome
            .resume_instruction
            .as_deref()
            .filter(|text| !text.trim().is_empty())
    {
        out.push('\n');
        out.push_str(instruction.trim_end());
    }
    let report = outcome.report.trim_end();
    if !report.is_empty() {
        out.push_str("\n\n");
        out.push_str(report);
    }
    out
}

fn format_review(review: &SubagentReview) -> anyhow::Result<String> {
    let kind = match review.kind {
        SubagentReviewKind::Permission => "permission",
        SubagentReviewKind::Question => "question",
    };
    let worker = if review.label != review.handle {
        format!("`{}` — {}", review.handle, review.label)
    } else {
        format!("`{}`", review.handle)
    };
    let decisions = review
        .allowed_decisions
        .iter()
        .map(|decision| format!("`{decision}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = format!(
        "### `{}` ({kind} · rev {})\n- Worker: {worker}\n- Actor: {}\n- Title: {}\n- Allowed decisions: {decisions}",
        review.ticket, review.revision, review.actor, review.title
    );
    let detail = review.detail.trim_end();
    if !detail.is_empty() {
        out.push_str("\n\n");
        out.push_str(detail);
    }
    if let Some(schema) = review.answer_schema.as_ref() {
        out.push_str("\n\nAnswer schema:\n```json\n");
        out.push_str(&serde_json::to_string_pretty(schema)?);
        out.push_str("\n```");
    }
    Ok(out)
}

fn format_running(descriptor: &SubagentDescriptor) -> String {
    let state = match descriptor.state {
        AssignmentLifecycle::Queued => "queued",
        AssignmentLifecycle::Starting => "starting",
        AssignmentLifecycle::Running => "running",
        AssignmentLifecycle::WaitingForReview => "waiting_for_review",
        AssignmentLifecycle::Done => "done",
        AssignmentLifecycle::Failed => "failed",
        AssignmentLifecycle::Cancelled => "cancelled",
    };
    let label = descriptor
        .label
        .as_ref()
        .map_or_default(|label| format!(" — {label}"));
    let mut meta = vec![state];
    if let Some(candidate) = descriptor.candidate.as_deref() {
        meta.push(candidate);
    }
    format!("- `{}`{label} ({})", descriptor.handle, meta.join(" · "))
}

fn minutes_until(time_ms: u64) -> Option<u64> {
    let left_ms = time_ms.checked_sub(milliseconds(SystemTime::now()))?;
    Some(left_ms.div_ceil(60_000))
}

fn format_duration(elapsed_ms: u64) -> String {
    if elapsed_ms < 1_000 {
        return format!("{elapsed_ms}ms");
    }
    let seconds = elapsed_ms / 1_000;
    let millis = elapsed_ms % 1_000;
    if millis == 0 {
        format!("{seconds}s")
    } else {
        let mut frac = format!("{millis:03}");
        while frac.ends_with('0') {
            frac.pop();
        }
        format!("{seconds}.{frac}s")
    }
}

fn wakeup_prompt(snapshot: &JoinSnapshot, new_posts: Option<String>) -> anyhow::Result<String> {
    let complete = snapshot.live.is_empty() && snapshot.reviews.is_empty();
    let (source, template) = if !snapshot.reviews.is_empty() {
        ("delegation/join_next_review.md", prompts::JOIN_NEXT_REVIEW)
    } else if complete {
        (
            "delegation/join_next_complete.md",
            prompts::JOIN_NEXT_COMPLETE,
        )
    } else {
        (
            "delegation/join_next_running.md",
            prompts::JOIN_NEXT_RUNNING,
        )
    };
    let next_step = prompts::render_static(source, template)?;
    let sections: Vec<String> = std::iter::once(join_sections(snapshot)?)
        .chain(new_posts)
        .collect();
    let sections = sections.join("\n\n");
    prompts::render(
        "delegation/join_wakeup.md",
        prompts::JOIN_WAKEUP,
        &[("sections", &sections), ("next_step", &next_step)],
    )
}

fn stalled_prompt(snapshot: &JoinSnapshot) -> anyhow::Result<String> {
    let sections = join_sections(snapshot)?;
    prompts::render(
        "delegation/join_stalled.md",
        prompts::JOIN_STALLED,
        &[("sections", &sections)],
    )
}
