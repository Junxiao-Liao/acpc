use crate::model_effort::{
    apply_thought_level_if_available, restore_remembered_thought_level_for_tier,
};
use crate::orchestration::control::{RuntimeOrchestration, SubagentControl};
use crate::orchestration::delegated::open_delegated_connection;
use crate::orchestration::policy::{DelegationChannel, OrchestrationTier};
use crate::session::Session;

pub struct ChildSession {
    pub projection_id: String,
    pub native: Option<Session>,
    pub control: SubagentControl,
    pub tier: OrchestrationTier,
    pub worker_name: String,
    pub spawn_seq: u64,
    pub parent_scope: String,
    pub fallback_enabled: bool,
    pub harness_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    instructions: String,
    bootstrapped: bool,
    resume_context: Option<String>,
    resume_context_injected: bool,
    native_resumed: bool,
}

impl ChildSession {
    #[allow(clippy::too_many_arguments)]
    pub async fn open(
        config: &RuntimeOrchestration,
        harness_id: &str,
        model_id: Option<&str>,
        effort: Option<&str>,
        projection_id: String,
        tier: OrchestrationTier,
        worker_name: String,
        spawn_seq: u64,
        parent_scope: String,
        native_resume_session_id: Option<&str>,
        recovery_context: Option<&str>,
    ) -> anyhow::Result<Self> {
        let harness = config.registry.harness(harness_id)?.clone();
        let wire_cwd = harness.wire_cwd(&config.local_cwd)?.to_owned();
        let (connection, mut delegation) =
            open_delegated_connection(&harness, &config.local_cwd, &config.active, tier, true)
                .await?;
        if let Some(brief) =
            crate::orchestration::session_brief::session_context_brief(config).await
        {
            append_session_brief(&mut delegation, &brief);
        }
        let control = delegation.control();
        let native_resumed = native_resume_session_id.is_some();
        let resume_context_injected = !native_resumed
            && recovery_context.is_some()
            && connection.capabilities().system_prompt;
        let session_recovery_context = recovery_context.filter(|_| resume_context_injected);
        let retained_resume_context = if native_resumed {
            None
        } else {
            recovery_context.map(str::to_owned)
        };
        let mut native = match native_resume_session_id {
            Some(native_session_id) => {
                connection
                    .resume_session_with_delegation(&wire_cwd, native_session_id, delegation)
                    .await?
            }
            None => {
                connection
                    .new_session_with_context_and_delegation(
                        &wire_cwd,
                        session_recovery_context,
                        &[],
                        delegation,
                    )
                    .await?
            }
        };
        crate::model_effort::record_session_model_effort_options(
            &native,
            &config.store,
            harness_id,
        )
        .await;
        let requested_model = model_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if let Some(model_id) = requested_model.as_deref()
            && native.controls().current_model.as_deref() != Some(model_id)
        {
            if let Err(error) = native.set_model(model_id).await {
                native.shutdown().await;
                return Err(error);
            }
            crate::model_effort::record_session_model_effort_options(
                &native,
                &config.store,
                harness_id,
            )
            .await;
        }
        let applied_effort = match effort {
            Some(level) => apply_thought_level_if_available(&mut native, level).await,
            None => false,
        };
        if !applied_effort {
            restore_remembered_thought_level_for_tier(
                &mut native,
                &config.store,
                harness_id,
                requested_model.as_deref(),
                Some(crate::tier_preferences::protocol_tier(tier)),
            )
            .await;
        }
        if let Some(mode_id) = config.approval_mode.as_deref() {
            if let Err(error) = native.set_mode_or_manual_fallback(mode_id).await {
                native.shutdown().await;
                return Err(error);
            }
        }
        let fallback_enabled = tier != OrchestrationTier::Worker
            && native
                .delegation
                .as_ref()
                .is_none_or(|delegation| delegation.channel != DelegationChannel::Mcp);
        let instructions = native
            .delegation
            .as_ref()
            .filter(|delegation| delegation.bootstrap_pending)
            .map(|delegation| delegation.instructions.clone())
            .unwrap_or_default();
        let bootstrapped = native
            .delegation
            .as_ref()
            .is_some_and(|delegation| !delegation.bootstrap_pending);
        let model_id = native.controls().current_model.clone().or(requested_model);
        let effort = native
            .controls()
            .thought_level_option()
            .and_then(|option| option.current_value_str())
            .map(str::to_owned);
        Ok(Self {
            projection_id,
            native: Some(native),
            control,
            tier,
            worker_name,
            spawn_seq,
            parent_scope,
            fallback_enabled,
            harness_id: harness_id.to_owned(),
            model_id,
            effort,
            instructions,
            bootstrapped,
            resume_context: retained_resume_context,
            resume_context_injected,
            native_resumed,
        })
    }

    pub fn native_session_id(&self) -> Option<&str> {
        self.native.as_ref().map(|session| session.native_id.as_str())
    }

    pub fn prompt_for_task(&mut self, task: &str) -> anyhow::Result<String> {
        let mut effective = task.to_owned();
        if self.native_resumed {
            effective = crate::orchestration::policy::resume_continuation(task)?;
        } else if let Some(context) = self.resume_context.take() {
            let continuation = crate::orchestration::policy::resume_continuation(task)?;
            effective = if self.resume_context_injected {
                continuation
            } else {
                crate::orchestration::policy::resume_wrapped_task(&context, &continuation)?
            };
        }
        if self.bootstrapped || self.instructions.is_empty() {
            return Ok(effective);
        }
        self.bootstrapped = true;
        crate::orchestration::policy::first_prompt(&self.instructions, &effective)
    }

    pub async fn shutdown(mut self) {
        if let Some(native) = self.native.take() {
            native.shutdown().await;
        }
        self.control.shutdown_children().await;
    }
}

fn append_session_brief(
    delegation: &mut crate::orchestration::control::SessionDelegation,
    brief: &str,
) {
    if let Some(prompt) = delegation.system_prompt.as_mut() {
        *prompt = append_block(prompt, brief);
    } else {
        delegation.instructions = append_block(&delegation.instructions, brief);
    }
}

fn append_block(base: &str, block: &str) -> String {
    format!("{}\n\n{}", base.trim_end(), block)
}
