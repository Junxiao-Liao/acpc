use std::sync::Arc;

use tokio::sync::mpsc;

use super::{
    ChildSession, ControlShared, ProjectionSender, WorkerAnswer, WorkingTurn,
    answer_unless_stopped, child_meta, refresh_policy_mode,
};
use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::answer::AnswerCollection;
use crate::research::{AddedText, ResearchHandle};
use crate::session::{PromptSteering, SteerOutcome};

pub(super) fn child_secrets(child: &ChildSession) -> Vec<String> {
    vec![
        child.control.token().to_owned(),
        child.control.endpoint().location,
    ]
}

pub(super) struct ChildStepRequest<'a> {
    pub prompt: &'a str,
    pub turn: &'a Arc<WorkingTurn>,
    pub parent_control: &'a Arc<ControlShared>,
    pub assignment_handle: &'a str,
    pub assignment_sender: &'a ProjectionSender,
    pub review_router: Option<Arc<dyn DecisionReviewRouter>>,
    pub watched_tools: &'a Option<(ResearchHandle, Option<&'a str>)>,
    pub follow_up: Option<&'a AddedText>,
}

pub(super) async fn collect_child_step(
    child: &mut ChildSession,
    request: ChildStepRequest<'_>,
    applied_policy: &mut Option<acpc_protocol::approval_mode::ApprovalPolicy>,
) -> anyhow::Result<WorkerAnswer> {
    let ChildStepRequest {
        prompt,
        turn,
        parent_control,
        assignment_handle,
        assignment_sender,
        review_router,
        watched_tools,
        follow_up,
    } = request;
    let meta = child_meta(child);
    let secrets = child_secrets(child);
    let native = child
        .native
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("orchestrated child is closed"))?;
    let limits = child.control.shared().tool_limits().cloned();
    if limits.is_none() {
        refresh_policy_mode(native, assignment_sender, applied_policy).await?;
    }
    let mut steering = new_child_steering(native.controls().takes_input_during_turn);
    let steer_tx = steering.as_ref().map(|(tx, _, _)| tx.clone());
    set_child_steer(parent_control, assignment_handle, steer_tx).await;
    let steering_pipe = steering.as_mut().map(|(_, pipe, _)| pipe);
    let answer = answer_unless_stopped(
        turn,
        limits.as_deref(),
        AnswerCollection {
            session: native,
            prompt,
            scope: &child.projection_id,
            sender: assignment_sender,
            cancellation: turn.cancellation.child_token(),
            meta: &meta,
            secrets,
            fallback_enabled: child.fallback_enabled,
            review_router,
            steering: steering_pipe,
            research: watched_tools.clone(),
        },
    )
    .await;
    set_child_steer(parent_control, assignment_handle, None).await;
    drain_undelivered_steers(steering.map(|(_, pipe, rx)| (pipe, rx)), follow_up);
    answer
}

pub(super) async fn child_follow_up(
    parent_control: &ControlShared,
    assignment_handle: &str,
) -> Option<Arc<AddedText>> {
    parent_control
        .state
        .lock()
        .await
        .assignments
        .get(assignment_handle)
        .map(|entry| Arc::clone(&entry.follow_up))
}

pub(super) async fn set_child_steer(
    parent_control: &ControlShared,
    assignment_handle: &str,
    steer_tx: Option<mpsc::UnboundedSender<String>>,
) {
    if let Some(entry) = parent_control
        .state
        .lock()
        .await
        .assignments
        .get_mut(assignment_handle)
    {
        entry.steer_tx = steer_tx;
    }
}

pub(super) fn append_follow_up(prompt: &mut String, follow_up: Option<&AddedText>) {
    if let Some(extra) = follow_up.and_then(AddedText::take) {
        prompt.push_str("\n\n");
        prompt.push_str(&extra);
    }
}

pub(super) fn new_child_steering(
    enabled: bool,
) -> Option<(
    mpsc::UnboundedSender<String>,
    PromptSteering,
    mpsc::UnboundedReceiver<SteerOutcome>,
)> {
    if !enabled {
        return None;
    }
    let (steer_tx, steer_rx) = mpsc::unbounded_channel();
    let (outcome_tx, outcome_rx) = mpsc::unbounded_channel();
    Some((
        steer_tx,
        PromptSteering::new(steer_rx, outcome_tx),
        outcome_rx,
    ))
}

pub(super) fn drain_undelivered_steers(
    steering: Option<(PromptSteering, mpsc::UnboundedReceiver<SteerOutcome>)>,
    follow_up: Option<&AddedText>,
) {
    let Some((mut pipe, mut outcomes)) = steering else {
        return;
    };
    pipe.requests.close();
    let Some(follow_up) = follow_up else {
        return;
    };
    while let Ok(outcome) = outcomes.try_recv() {
        if let SteerOutcome::Rejected(text) | SteerOutcome::Idle(text) = outcome {
            follow_up.add(&text);
        }
    }
    while let Ok(text) = pipe.requests.try_recv() {
        follow_up.add(&text);
    }
}
