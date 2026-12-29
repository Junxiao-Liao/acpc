use acpc_protocol::orchestration::FailureKind;
use std::sync::Arc;

use super::{
    DriverInput, Failure, HISTORY_WRITER_CLOSED, STEERING_CHANNEL_CLOSED, SteerOutcome,
    TurnOutcome, TurnQueue, VecDeque, anyhow, mpsc, t,
};
use crate::orchestration::control::ControlShared;
use crate::research::AddedText;
use crate::turn_queue::{Cancellation, CancellationOrigin};

pub(super) struct SteeringFlow<'a> {
    queue: &'a TurnQueue,
    forwarded: VecDeque<String>,
    sender: mpsc::UnboundedSender<String>,
    added_text: Option<Arc<AddedText>>,
    live_control: Option<Arc<ControlShared>>,
    interrupting: bool,
}

impl<'a> SteeringFlow<'a> {
    pub(super) fn new(queue: &'a TurnQueue, sender: mpsc::UnboundedSender<String>) -> Self {
        Self {
            queue,
            forwarded: VecDeque::new(),
            sender,
            added_text: None,
            live_control: None,
            interrupting: false,
        }
    }

    pub(super) fn with_added_text(
        queue: &'a TurnQueue,
        sender: mpsc::UnboundedSender<String>,
        added_text: Arc<AddedText>,
        live_control: Arc<ControlShared>,
    ) -> Self {
        Self {
            added_text: Some(added_text),
            live_control: Some(live_control),
            ..Self::new(queue, sender)
        }
    }

    async fn new_input(
        &mut self,
        turn: &crate::turn_queue::QueuedTurn,
        steering_supported: bool,
        skip_interrupting: bool,
    ) -> anyhow::Result<()> {
        if (skip_interrupting && self.interrupting) || turn.cancellation.is_cancelled() {
            return Ok(());
        }
        if steering_supported {
            return self.forward_waiting().await;
        }
        if !self.queue.message_waits_first().await {
            return Ok(());
        }
        if self.interrupt(turn).await? {
            self.interrupting = true;
        }
        Ok(())
    }

    async fn follow(
        &mut self,
        turn: &crate::turn_queue::QueuedTurn,
        outcome: SteerOutcome,
    ) -> anyhow::Result<()> {
        match outcome {
            SteerOutcome::Accepted(text) => self.accepted(turn, &text).await,
            SteerOutcome::Idle(_text) => Ok(()),
            SteerOutcome::Rejected(text) => self.rejected(turn, &text).await,
        }
    }

    async fn accepted(
        &mut self,
        turn: &crate::turn_queue::QueuedTurn,
        text: &str,
    ) -> anyhow::Result<()> {
        self.remove_forwarded(text);
        if self.interrupting || turn.cancellation.is_cancelled() {
            return Ok(());
        }
        self.queue.promote_waiting_front(turn.id, text).await?;
        self.forward_waiting().await
    }

    async fn rejected(
        &mut self,
        turn: &crate::turn_queue::QueuedTurn,
        text: &str,
    ) -> anyhow::Result<()> {
        if let Some(added_text) = self.added_text.as_ref().map(Arc::clone) {
            let has_live = match self.live_control.as_deref() {
                Some(control) => control.has_live_assignments().await,
                None => true,
            };
            if has_live {
                self.remove_forwarded(text);
                if !self.interrupting && !turn.cancellation.is_cancelled() && added_text.add(text) {
                    self.queue.promote_waiting_front(turn.id, text).await?;
                }
                return Ok(());
            }
        }
        if !self.interrupting && !turn.cancellation.is_cancelled() && self.interrupt(turn).await? {
            self.interrupting = true;
        }
        Ok(())
    }

    async fn interrupt(&self, turn: &crate::turn_queue::QueuedTurn) -> anyhow::Result<bool> {
        self.queue
            .cancel_active_because(turn.id, CancellationOrigin::SteeringFallbackInterrupt)
            .await
    }

    async fn forward_waiting(&mut self) -> anyhow::Result<()> {
        for text in self.queue.hand_over_waiting(self.forwarded.len()).await {
            self.sender
                .send(text.clone())
                .map_err(|_| anyhow!(t!(STEERING_CHANNEL_CLOSED).to_string()))?;
            self.forwarded.push_back(text);
        }
        Ok(())
    }

    fn remove_forwarded(&mut self, text: &str) {
        if self.forwarded.front().is_some_and(|front| front == text) {
            self.forwarded.pop_front();
            return;
        }
        if let Some(index) = self
            .forwarded
            .iter()
            .position(|candidate| candidate == text)
        {
            self.forwarded.remove(index);
        }
    }
}

pub(super) struct TurnWaitContext<'a> {
    pub(super) input: &'a DriverInput,
    pub(super) turn: &'a crate::turn_queue::QueuedTurn,
    pub(super) prompt_cancellation: Cancellation,
    pub(super) steering: Option<TurnSteering<'a>>,
}

pub(super) struct TurnSteering<'a> {
    pub(super) supported: bool,
    pub(super) outcomes: mpsc::UnboundedReceiver<SteerOutcome>,
    pub(super) flow: SteeringFlow<'a>,
}

impl TurnSteering<'_> {
    async fn next_outcome(steering: &mut Option<Self>) -> SteerOutcome {
        if let Some(steering) = steering
            && steering.supported
            && let Some(outcome) = steering.outcomes.recv().await
        {
            return outcome;
        }
        std::future::pending().await
    }
}

pub(super) async fn wait_orchestrated<F>(
    run: std::pin::Pin<&mut F>,
    context: TurnWaitContext<'_>,
) -> anyhow::Result<TurnOutcome>
where
    F: std::future::Future<Output = anyhow::Result<()>>,
{
    wait_turn(run, context, true, |result| {
        result.map(|()| TurnOutcome::Finished)
    })
    .await
}

pub(super) async fn wait_for_outcome<F>(
    prompt: std::pin::Pin<&mut F>,
    context: TurnWaitContext<'_>,
) -> anyhow::Result<TurnOutcome>
where
    F: std::future::Future<Output = anyhow::Result<TurnOutcome>>,
{
    wait_turn(prompt, context, false, |result| result).await
}

async fn wait_turn<F, T>(
    mut run: std::pin::Pin<&mut F>,
    mut context: TurnWaitContext<'_>,
    orchestrated: bool,
    map_outcome: fn(anyhow::Result<T>) -> anyhow::Result<TurnOutcome>,
) -> anyhow::Result<TurnOutcome>
where
    F: std::future::Future<Output = anyhow::Result<T>>,
{
    let mut writer_failure = context
        .input
        .store
        .writer_failure_watch(context.input.logical_session_id);
    let failed_before = writer_failure.borrow_and_update().clone();
    if let Some(message) = failed_before {
        context
            .prompt_cancellation
            .cancel(CancellationOrigin::DeliveryOrStorageError);
        let _ = run.await;
        return Err(Failure::error(FailureKind::HistoryNotSaved, message));
    }
    enum Wait<T> {
        Completed(anyhow::Result<T>),
        Shutdown,
        WriterFailed(String),
        NewInput,
        Steering(SteerOutcome),
    }
    loop {
        let selected = tokio::select! {
            biased;
            _ = context.input.shared.cancellation.cancelled() => Wait::Shutdown,
            failed = writer_failure.wait_for(Option::is_some) => {
                let message = failed.ok().and_then(|failure| failure.clone());
                Wait::WriterFailed(
                    message.unwrap_or_else(|| t!(HISTORY_WRITER_CLOSED).to_string()),
                )
            }
            result = &mut run => Wait::Completed(result),
            _ = context.input.shared.notify.notified() => Wait::NewInput,
            outcome = TurnSteering::next_outcome(&mut context.steering) => Wait::Steering(outcome),
        };
        match selected {
            Wait::Completed(result) => break map_outcome(result),
            Wait::Shutdown => {
                context
                    .turn
                    .cancellation
                    .cancel(CancellationOrigin::SessionShutdown);
                break map_outcome(run.await);
            }
            Wait::WriterFailed(message) => {
                context
                    .prompt_cancellation
                    .cancel(CancellationOrigin::DeliveryOrStorageError);
                let _ = run.await;
                break Err(Failure::error(FailureKind::HistoryNotSaved, message));
            }
            Wait::NewInput => {
                if let Some(steering) = &mut context.steering {
                    steering
                        .flow
                        .new_input(context.turn, steering.supported, orchestrated)
                        .await?;
                }
            }
            Wait::Steering(outcome) => {
                if let Some(steering) = &mut context.steering {
                    steering.flow.follow(context.turn, outcome).await?;
                }
            }
        }
    }
}
