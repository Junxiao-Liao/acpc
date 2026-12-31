use acpc_protocol::orchestration::FailureKind;
use rust_i18n::t;

use super::{
    ActiveContext, AssignmentLaunch, ChildSession, Failure, WorkingTurn, apply_opening_mode,
    await_delivery, persist_native_session, publish_current_model, publish_notice,
};
use crate::failure::kind_of;
use crate::orchestration::child::ChildOpenRequest;
use crate::orchestration::compaction::{CompactionRequest, compact};
use crate::orchestration::policy::{resume_continuation, resume_default_guidance};
use crate::orchestration::strings::{
    WORKER_CONTEXT_COMPACTED, WORKER_CONTEXT_EXHAUSTED, WORKER_CONTEXT_ROTATED,
};
use crate::orchestration::usage_update::ContextUsage;

const MAX_CONTEXT_ROTATIONS: usize = 2;

pub(crate) struct ContextRelief<'a> {
    active: &'a ActiveContext,
    launch: &'a AssignmentLaunch,
    turn: &'a std::sync::Arc<WorkingTurn>,
    rotations_left: usize,
}

impl<'a> ContextRelief<'a> {
    pub(crate) fn new(
        active: &'a ActiveContext,
        launch: &'a AssignmentLaunch,
        turn: &'a std::sync::Arc<WorkingTurn>,
    ) -> Self {
        Self {
            active,
            launch,
            turn,
            rotations_left: MAX_CONTEXT_ROTATIONS,
        }
    }

    pub(crate) async fn before_next_prompt(
        &mut self,
        child: &mut ChildSession,
        prompt: String,
    ) -> anyhow::Result<String> {
        let nearly_full = child
            .native
            .as_ref()
            .and_then(|native| native.last_context_usage)
            .is_some_and(ContextUsage::needs_compaction);
        if !nearly_full {
            return Ok(prompt);
        }
        if self.compacted(child).await {
            return Ok(child.told_to_read_board_again(prompt));
        }
        if self.rotations_left == 0 {
            return Ok(prompt);
        }
        self.rotate(child, &prompt).await
    }

    pub(crate) async fn after_overflow(
        &mut self,
        child: &mut ChildSession,
        failure: &anyhow::Error,
    ) -> anyhow::Result<String> {
        if self.rotations_left == 0 {
            return Err(Failure::error(
                FailureKind::ContextFull,
                t!(WORKER_CONTEXT_EXHAUSTED, count = MAX_CONTEXT_ROTATIONS).into_owned(),
            ));
        }
        let guidance = resume_default_guidance()?;
        let session_is_idle = matches!(
            kind_of(failure),
            Some(FailureKind::Cancelled | FailureKind::ContextFull)
        );
        if session_is_idle && self.compacted(child).await {
            self.rotations_left -= 1;
            let prompt = resume_continuation(&guidance)?;
            return Ok(child.told_to_read_board_again(prompt));
        }
        self.rotate(child, &guidance).await
    }

    async fn compacted(&self, child: &mut ChildSession) -> bool {
        let Some(native) = child.native.as_mut() else {
            return false;
        };
        let compacted = compact(CompactionRequest {
            session: native,
            sender: &self.active.sender,
            scope: &self.turn.opening.projection_id,
            cancellation: &self.turn.cancellation,
            signs_of_life: &self.turn.signs_of_life,
        })
        .await
        .unwrap_or(false);
        if compacted {
            let notice = t!(WORKER_CONTEXT_COMPACTED);
            publish_notice(self.active, &self.turn.opening, "info", &notice).await;
        }
        compacted
    }

    async fn rotate(&mut self, child: &mut ChildSession, guidance: &str) -> anyhow::Result<String> {
        self.rotations_left -= 1;
        let opening = &self.turn.opening;
        let notice = t!(WORKER_CONTEXT_ROTATED);
        publish_notice(self.active, opening, "warning", &notice).await;
        self.close_full_session(child).await;
        let recovery_context = self.recovery_context().await;
        let request = ChildOpenRequest {
            config: &self.active.config,
            harness_id: &opening.harness,
            model_id: self.launch.model_id.as_deref(),
            effort: self.launch.effort.as_deref(),
            projection_id: opening.projection_id.clone(),
            tier: opening.tier,
            control: child.control.clone(),
            worker_name: opening.worker.clone(),
            spawn_seq: child.spawn_seq,
            parent_scope: self.active.scope.clone(),
            native_resume_session_id: None,
            recovery_context: recovery_context.as_deref(),
        };
        let cancellation = &self.turn.cancellation;
        *child = tokio::select! {
            biased;
            _ = cancellation.cancelled() => {
                anyhow::bail!("worker '{}' cancelled", opening.worker);
            }
            opened = Box::pin(ChildSession::open(request)) => opened?,
        };
        apply_opening_mode(child, self.active).await?;
        let native_session_id = child.native_session_id().map(str::to_owned);
        persist_native_session(self.active, opening, native_session_id.as_deref()).await;
        publish_current_model(self.active, opening, child, native_session_id.as_deref()).await;
        if let Some(native) = child.native.as_mut() {
            native.working_turn = Some(std::sync::Arc::clone(self.turn));
        }
        self.turn.signs_of_life.start_with_empty_context();
        child.prompt_for_task(guidance)
    }

    async fn close_full_session(&self, child: &mut ChildSession) {
        let Some(mut native) = child.native.take() else {
            return;
        };
        if let Some(broker) = self.active.sender.broker.as_ref() {
            broker.forget_closed_worker(native.scope).await;
        }
        native.detach_delegation();
        native.shutdown().await;
    }

    async fn recovery_context(&self) -> Option<String> {
        let config = &self.active.config;
        await_delivery(&self.active.sender).await;
        let record = config
            .store
            .load_subagent_assignment(&config.logical_session_id, &self.turn.opening.projection_id)
            .await
            .ok()??;
        crate::orchestration::recovery::compile_recovery_context(
            &config.store,
            &config.logical_session_id,
            &record,
            &config.local_cwd,
        )
        .await
    }
}
