use std::sync::Arc;

use tokio::sync::mpsc;

use super::{
    ChildSession, ControlShared, ProjectionSender, WorkerAnswer, WorkingTurn,
    answer_unless_stopped, child_meta, refresh_policy_mode,
};
use crate::approvals::review_routing::DecisionReviewRouter;
use crate::orchestration::answer::AnswerCollection;
use crate::research::{Added, AddedText, ResearchHandle};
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
    if let Some(follow_up) = follow_up {
        follow_up.taken_text_is_sent().await;
    }
    let (steer_tx, steering_requests) = mpsc::unbounded_channel();
    let (text_tx, text_rx) = mpsc::unbounded_channel();
    let (outcome_tx, outcomes) = mpsc::unbounded_channel();
    let mut steering = native
        .controls()
        .takes_input_during_turn
        .then(|| PromptSteering::new(text_rx, outcome_tx));
    let steer_tx = steering.is_some().then_some(steer_tx);
    set_child_steer(parent_control, assignment_handle, steer_tx).await;
    let answering = async {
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
                steering: steering.as_mut(),
                research: watched_tools.clone(),
            },
        )
        .await;
        set_child_steer(parent_control, assignment_handle, None).await;
        drop(steering);
        answer
    };
    let (answer, ()) = tokio::join!(
        answering,
        steer_child(steering_requests, text_tx, outcomes, follow_up)
    );
    answer
}

async fn steer_child(
    mut requests: mpsc::UnboundedReceiver<Added>,
    to_harness: mpsc::UnboundedSender<String>,
    mut outcomes: mpsc::UnboundedReceiver<SteerOutcome>,
    follow_up: Option<&AddedText>,
) {
    let mut unanswered: Vec<(String, Added)> = Vec::new();
    loop {
        tokio::select! {
            biased;
            outcome = outcomes.recv() => {
                let Some(outcome) = outcome else { break };
                let (accepted, text) = match outcome {
                    SteerOutcome::Accepted(text) => (true, text),
                    SteerOutcome::Idle(text) | SteerOutcome::Rejected(text) => (false, text),
                };
                let Some(index) = unanswered.iter().position(|(sent, _)| *sent == text) else {
                    continue;
                };
                match unanswered.remove(index) {
                    (_, Added::Post(post)) if accepted => post.received().await,
                    (_, added) if !accepted => add_to(follow_up, added),
                    _ => {}
                }
            }
            Some(added) = requests.recv() => {
                let text = match &added {
                    Added::Message(message) => Some(message.clone()),
                    Added::Post(post) => {
                        let arriving = unanswered.iter().filter_map(|(_, added)| match added {
                            Added::Post(post) => Some(post),
                            Added::Message(_) => None,
                        });
                        post.shown_if_unread(arriving).await
                    }
                };
                if let Some(text) = text {
                    let _ = to_harness.send(text.clone());
                    unanswered.push((text, added));
                }
            }
        }
    }
    requests.close();
    for (_, added) in unanswered {
        add_to(follow_up, added);
    }
    while let Some(added) = requests.recv().await {
        add_to(follow_up, added);
    }
}

fn add_to(follow_up: Option<&AddedText>, added: Added) {
    if let Some(follow_up) = follow_up {
        follow_up.add(added);
    }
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
    steer_tx: Option<mpsc::UnboundedSender<Added>>,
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

pub(super) async fn append_follow_up(prompt: &mut String, follow_up: Option<&AddedText>) {
    if let Some(follow_up) = follow_up
        && let Some(extra) = follow_up.take().await
    {
        prompt.push_str("\n\n");
        prompt.push_str(&extra);
    }
}
