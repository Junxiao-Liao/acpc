use super::*;

pub(super) struct SteeringFlow<'a> {
    queue: &'a TurnQueue,
    forwarded: VecDeque<String>,
    sender: mpsc::UnboundedSender<String>,
    interrupting: bool,
}

impl<'a> SteeringFlow<'a> {
    pub(super) fn new(queue: &'a TurnQueue, sender: mpsc::UnboundedSender<String>) -> Self {
        Self {
            queue,
            forwarded: VecDeque::new(),
            sender,
            interrupting: false,
        }
    }

    pub(super) async fn new_input(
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
        if self.queue.waiting_front().await.is_none() {
            return Ok(());
        }
        if self.queue.cancel_active(turn.id).await? {
            self.interrupting = true;
        }
        Ok(())
    }

    pub(super) async fn accepted(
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

    pub(super) async fn rejected(
        &mut self,
        turn: &crate::turn_queue::QueuedTurn,
    ) -> anyhow::Result<()> {
        if !self.interrupting && !turn.cancellation.is_cancelled()
            && self.queue.cancel_active(turn.id).await?
        {
            self.interrupting = true;
        }
        Ok(())
    }

    async fn forward_waiting(&mut self) -> anyhow::Result<()> {
        let waiting = self.queue.waiting_texts().await;
        for text in waiting.into_iter().skip(self.forwarded.len()) {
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
        if let Some(index) = self.forwarded.iter().position(|candidate| candidate == text) {
            self.forwarded.remove(index);
        }
    }
}

pub(super) struct TurnWaitContext<'a> {
    pub(super) input: &'a DriverInput,
    pub(super) turn: &'a crate::turn_queue::QueuedTurn,
    pub(super) prompt_cancellation: tokio_util::sync::CancellationToken,
    pub(super) steering_supported: bool,
    pub(super) steer_outcome_rx: mpsc::UnboundedReceiver<SteerOutcome>,
    pub(super) steering: SteeringFlow<'a>,
}

pub(super) async fn wait_orchestrated<F>(
    mut run: std::pin::Pin<&mut F>,
    mut context: TurnWaitContext<'_>,
) -> anyhow::Result<TurnOutcome>
where
    F: std::future::Future<Output = anyhow::Result<()>>,
{
    let mut writer_failure = context
        .input
        .store
        .writer_failure_watch(context.input.logical_session_id);
    if let Some(message) = context
        .input
        .store
        .writer_fatal_error(context.input.logical_session_id)
        .await
    {
        context.prompt_cancellation.cancel();
        let _ = run.await;
        return Err(DriverError::history_write_failed(message));
    }
    enum Wait {
        Completed(anyhow::Result<()>),
        Shutdown,
        WriterFailed(String),
        WriterRecovered,
        NewInput,
        Steering(Option<SteerOutcome>),
    }
    loop {
        let selected = tokio::select! {
            biased;
            _ = context.input.shared.cancellation.cancelled() => Wait::Shutdown,
            changed = writer_failure.changed() => {
                if changed.is_err() {
                    Wait::WriterFailed(t!(HISTORY_WRITER_CLOSED).to_string())
                } else if let Some(message) = writer_failure.borrow().clone() {
                    Wait::WriterFailed(message)
                } else {
                    Wait::WriterRecovered
                }
            }
            result = &mut run => Wait::Completed(result),
            _ = context.input.shared.notify.notified() => Wait::NewInput,
            outcome = context.steer_outcome_rx.recv(), if context.steering_supported => Wait::Steering(outcome),
        };
        match selected {
            Wait::Completed(result) => break result.map(|()| TurnOutcome::Finished),
            Wait::Shutdown => {
                context.turn.cancellation.cancel();
                break run.await.map(|()| TurnOutcome::Finished);
            }
            Wait::WriterFailed(message) => {
                context.prompt_cancellation.cancel();
                let _ = run.await;
                break Err(DriverError::history_write_failed(message));
            }
            Wait::WriterRecovered => {}
            Wait::NewInput => {
                if let Err(error) = context
                    .steering
                    .new_input(context.turn, context.steering_supported, true)
                    .await
                {
                    break Err(error);
                }
            }
            Wait::Steering(Some(SteerOutcome::Accepted(text))) => {
                if let Err(error) = context.steering.accepted(context.turn, &text).await {
                    break Err(error);
                }
            }
            Wait::Steering(Some(SteerOutcome::Idle(_text))) => {}
            Wait::Steering(Some(SteerOutcome::Rejected(_text))) => {
                if let Err(error) = context.steering.rejected(context.turn).await {
                    break Err(error);
                }
            }
            Wait::Steering(None) => {}
        }
    }
}

pub(super) async fn wait_solo<F>(
    mut prompt: std::pin::Pin<&mut F>,
    mut context: TurnWaitContext<'_>,
) -> anyhow::Result<TurnOutcome>
where
    F: std::future::Future<Output = anyhow::Result<TurnOutcome>>,
{
    let mut writer_failure = context
        .input
        .store
        .writer_failure_watch(context.input.logical_session_id);
    if let Some(message) = context
        .input
        .store
        .writer_fatal_error(context.input.logical_session_id)
        .await
    {
        context.prompt_cancellation.cancel();
        let _ = prompt.await;
        return Err(DriverError::history_write_failed(message));
    }
    enum Wait {
        Completed(anyhow::Result<TurnOutcome>),
        Shutdown,
        WriterFailed(String),
        WriterRecovered,
        NewInput,
        Steering(Option<SteerOutcome>),
    }
    loop {
        let selected = tokio::select! {
            biased;
            _ = context.input.shared.cancellation.cancelled() => Wait::Shutdown,
            changed = writer_failure.changed() => {
                if changed.is_err() {
                    Wait::WriterFailed(t!(HISTORY_WRITER_CLOSED).to_string())
                } else if let Some(message) = writer_failure.borrow().clone() {
                    Wait::WriterFailed(message)
                } else {
                    Wait::WriterRecovered
                }
            }
            result = &mut prompt => Wait::Completed(result),
            _ = context.input.shared.notify.notified() => Wait::NewInput,
            outcome = context.steer_outcome_rx.recv(), if context.steering_supported => Wait::Steering(outcome),
        };
        match selected {
            Wait::Completed(result) => break result,
            Wait::Shutdown => {
                context.turn.cancellation.cancel();
                break prompt.await;
            }
            Wait::WriterFailed(message) => {
                context.prompt_cancellation.cancel();
                let _ = prompt.await;
                break Err(DriverError::history_write_failed(message));
            }
            Wait::WriterRecovered => {}
            Wait::NewInput => {
                if let Err(error) = context
                    .steering
                    .new_input(context.turn, context.steering_supported, false)
                    .await
                {
                    break Err(error);
                }
            }
            Wait::Steering(Some(SteerOutcome::Accepted(text))) => {
                context.steering.accepted(context.turn, &text).await?;
            }
            Wait::Steering(Some(SteerOutcome::Idle(_text))) => {}
            Wait::Steering(Some(SteerOutcome::Rejected(_text))) => {
                if let Err(error) = context.steering.rejected(context.turn).await {
                    break Err(error);
                }
            }
            Wait::Steering(None) => {}
        }
    }
}
