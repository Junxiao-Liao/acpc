use std::collections::BTreeMap;

use uuid::Uuid;

use crate::orchestration::assignment::WorkingTurn;
use crate::orchestration::control::{JoinSnapshot, SubagentControl};
use crate::prompts;
use crate::research::AddedText;

#[derive(Default)]
pub(crate) struct JoinProgress {
    delivered_reviews: BTreeMap<String, u64>,
    stalled_reviews: usize,
    debounce_until: Option<tokio::time::Instant>,
}

pub(crate) async fn continuation_prompt(
    control: &SubagentControl,
    scope: &str,
    generation: Uuid,
    progress: &mut JoinProgress,
    cancellation: &tokio_util::sync::CancellationToken,
    turn: Option<&WorkingTurn>,
) -> anyhow::Result<Option<String>> {
    let shared = control.shared();
    let added_text = shared.added_text();
    loop {
        let notified = shared.state_changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(text) = added_text.and_then(AddedText::take) {
            return Ok(Some(text));
        }
        let Some(state) = shared.peek_join_state(scope, generation).await else {
            return Ok(None);
        };
        let new_review = state.review_revisions.iter().any(|(ticket, revision)| {
            progress
                .delivered_reviews
                .get(ticket)
                .is_none_or(|delivered| revision > delivered)
        });
        let resolved_review = progress
            .delivered_reviews
            .keys()
            .any(|ticket| !state.review_revisions.contains_key(ticket));
        if resolved_review {
            progress
                .delivered_reviews
                .retain(|ticket, _| state.review_revisions.contains_key(ticket));
        }
        if state.outcomes > 0 || new_review {
            progress.stalled_reviews = 0;
            if state.outcomes > 0 && state.reviews == 0 && state.live > 0 {
                let now = tokio::time::Instant::now();
                let deadline = *progress
                    .debounce_until
                    .get_or_insert_with(|| now + std::time::Duration::from_millis(75));
                if deadline > now {
                    tokio::select! {
                        _ = cancellation.cancelled() => anyhow::bail!("orchestration turn cancelled"),
                        _ = tokio::time::sleep_until(deadline) => {}
                        _ = notified.as_mut() => {}
                    }
                    continue;
                }
            }
            progress.debounce_until = None;
            let snapshot = control.take_join_snapshot(scope, generation).await;
            if snapshot.empty() {
                continue;
            }
            for review in &snapshot.reviews {
                progress
                    .delivered_reviews
                    .insert(review.ticket.clone(), review.revision);
            }
            return wakeup_prompt(&snapshot).map(Some);
        }
        progress.debounce_until = None;
        if state.reviews > 0 {
            if resolved_review {
                progress.stalled_reviews = 0;
            } else {
                progress.stalled_reviews += 1;
                if progress.stalled_reviews == 1 {
                    let snapshot = control.take_join_snapshot(scope, generation).await;
                    if !snapshot.reviews.is_empty() {
                        return stalled_prompt(&snapshot).map(Some);
                    }
                } else {
                    progress.stalled_reviews = 0;
                    Box::pin(
                        crate::orchestration::review_escalation::escalate_stalled_reviews(
                            &shared, scope, generation,
                        ),
                    )
                    .await;
                }
            }
        } else {
            progress.stalled_reviews = 0;
        }
        if let Some(turn) = turn {
            turn.wait_for_children(state.queued == state.live);
        }
        wait_for_change(notified, added_text, cancellation).await?;
    }
}

async fn wait_for_change(
    changed: impl Future<Output = ()>,
    added_text: Option<&AddedText>,
    cancellation: &tokio_util::sync::CancellationToken,
) -> anyhow::Result<()> {
    tokio::select! {
        _ = cancellation.cancelled() => anyhow::bail!("orchestration turn cancelled"),
        _ = changed => Ok(()),
        _ = arrival_of(added_text) => Ok(()),
    }
}

async fn arrival_of(added_text: Option<&AddedText>) {
    match added_text {
        Some(added_text) => added_text.arrived().await,
        None => std::future::pending().await,
    }
}

fn join_payload(snapshot: &JoinSnapshot) -> serde_json::Value {
    serde_json::json!({
        "outcomes": snapshot.results,
        "reviews": snapshot.reviews,
        "still_running": snapshot.live,
        "complete": snapshot.live.is_empty() && snapshot.reviews.is_empty(),
    })
}

fn wakeup_prompt(snapshot: &JoinSnapshot) -> anyhow::Result<String> {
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
    prompts::render(
        "delegation/join_wakeup.md",
        prompts::JOIN_WAKEUP,
        &[
            ("payload", &serde_json::to_string(&join_payload(snapshot))?),
            ("next_step", &next_step),
        ],
    )
}

fn stalled_prompt(snapshot: &JoinSnapshot) -> anyhow::Result<String> {
    prompts::render(
        "delegation/join_stalled.md",
        prompts::JOIN_STALLED,
        &[("payload", &serde_json::to_string(&join_payload(snapshot))?)],
    )
}
