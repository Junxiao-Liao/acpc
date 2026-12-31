use crate::diagnostics::LogFields;
use crate::failure::refused;
use crate::model_effort::{
    apply_thought_level_if_available, restore_remembered_thought_level_for_tier,
};
use crate::orchestration::boards::BoardSeat;
use crate::orchestration::control::{RuntimeOrchestration, SessionDelegation, SubagentControl};
use crate::orchestration::delegated::open_connection_with_control;
use crate::orchestration::open_elsewhere;
use crate::orchestration::policy::DelegationChannel;
use crate::prompts;
use crate::registry::Harness;
use crate::research::ResearchSeat;
use crate::session::{AdditionalDirectories, Session};
use crate::{NativeConnection, NewSession};
use acpc_protocol::orchestration::{FailureKind, Tier, ToolRights};

pub(crate) struct ChildSession {
    pub projection_id: String,
    pub native: Option<Session>,
    pub control: SubagentControl,
    pub tier: Tier,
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

pub(crate) struct ChildOpenRequest<'a> {
    pub config: &'a RuntimeOrchestration,
    pub harness_id: &'a str,
    pub model_id: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub projection_id: String,
    pub tier: Tier,
    pub control: SubagentControl,
    pub worker_name: String,
    pub spawn_seq: u64,
    pub parent_scope: String,
    pub native_resume_session_id: Option<&'a str>,
    pub recovery_context: Option<&'a str>,
}

impl ChildSession {
    pub(crate) async fn open(request: ChildOpenRequest<'_>) -> anyhow::Result<Self> {
        let ChildOpenRequest {
            config,
            harness_id,
            model_id,
            effort,
            projection_id,
            tier,
            control,
            worker_name,
            spawn_seq,
            parent_scope,
            native_resume_session_id,
            recovery_context,
        } = request;
        let harness = config.registry.harness(harness_id)?.clone();
        let wire_cwd = harness.wire_cwd(&config.local_cwd)?.to_owned();
        let (connection, mut delegation) =
            open_child_connection(config, &harness, model_id, control.clone(), tier).await?;
        let directories = AdditionalDirectories::of(&config.registry, &config.local_cwd).await;
        let connection = connection
            .with_additional_directories(directories)
            .logged_as(
                LogFields::new()
                    .session(config.logical_session_id.clone())
                    .worker(worker_name.clone())
                    .harness(harness_id),
            );
        if !control.shared().checks_citations()
            && let Some(brief) =
                crate::orchestration::session_brief::session_context_brief(config).await
        {
            append_session_brief(&mut delegation, &brief);
        }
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
        let mut native = open_child_native_session(
            connection,
            delegation,
            &wire_cwd,
            native_resume_session_id,
            session_recovery_context,
        )
        .await?;
        let requested_model =
            match configure_child_native(&mut native, config, harness_id, model_id, effort).await {
                Ok(requested_model) => requested_model,
                Err(error) => {
                    native.shutdown().await;
                    return Err(error);
                }
            };
        let fallback_enabled = control.shared().offers_tools(tier)
            && native
                .delegation
                .as_ref()
                .is_none_or(|delegation| delegation.channel != DelegationChannel::Mcp);
        let instructions = native
            .delegation
            .as_ref()
            .filter(|delegation| delegation.bootstrap_pending)
            .map_or_default(|delegation| delegation.instructions.clone());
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

    pub(crate) fn native_session_id(&self) -> Option<&str> {
        self.native
            .as_ref()
            .map(|session| session.native_id.as_str())
    }

    pub(crate) fn prompt_for_task(&mut self, task: &str) -> anyhow::Result<String> {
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
            effective = self.told_to_read_board_again(effective);
        }
        if let Some(limits) = self.control.shared().tool_limits() {
            effective = append_block(&limits.brief()?, &effective);
        }
        if self.bootstrapped || self.instructions.is_empty() {
            return Ok(effective);
        }
        self.bootstrapped = true;
        crate::orchestration::policy::first_prompt(&self.instructions, &effective)
    }

    pub(crate) fn told_to_read_board_again(&self, prompt: String) -> String {
        match self.control.shared().board_seat() {
            Some(_) => append_block(&prompt, prompts::BOARD_READ_AGAIN),
            None => prompt,
        }
    }

    pub(crate) async fn shutdown(mut self) {
        if let Some(native) = self.native.take() {
            native.shutdown().await;
        }
        self.control.shutdown_children().await;
    }
}

pub(crate) fn control_of_child(
    seat: Option<ResearchSeat>,
    board: Option<BoardSeat>,
    tool_rights: ToolRights,
) -> SubagentControl {
    let control = SubagentControl::new();
    if let Some(seat) = seat {
        control.shared().take_research_seat(seat);
    }
    if let Some(board) = board {
        control.shared().take_board_seat(board);
    }
    control.shared().limit_tools(tool_rights);
    control
}

fn append_session_brief(delegation: &mut SessionDelegation, brief: &str) {
    if let Some(prompt) = delegation.system_prompt.as_mut() {
        *prompt = append_block(prompt, brief);
    } else {
        delegation.instructions = append_block(&delegation.instructions, brief);
    }
}

fn append_block(base: &str, block: &str) -> String {
    format!("{}\n\n{}", base.trim_end(), block)
}

async fn open_child_connection(
    config: &RuntimeOrchestration,
    harness: &Harness,
    model_id: Option<&str>,
    control: SubagentControl,
    tier: Tier,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let RuntimeOrchestration {
        local_cwd, active, ..
    } = config;
    match config.elsewhere.as_deref() {
        Some(agents) => open_elsewhere(agents, model_id, control, active, tier).await,
        None => open_connection_with_control(control, harness, local_cwd, active, tier, true).await,
    }
}

async fn open_child_native_session(
    connection: NativeConnection,
    delegation: SessionDelegation,
    wire_cwd: &str,
    native_resume_session_id: Option<&str>,
    session_recovery_context: Option<&str>,
) -> anyhow::Result<Session> {
    match native_resume_session_id {
        Some(native_session_id) => {
            connection
                .resume_session(wire_cwd, native_session_id, Some(delegation))
                .await
        }
        None => {
            connection
                .new_session(NewSession {
                    context: session_recovery_context,
                    delegation: Some(delegation),
                    ..NewSession::in_directory(wire_cwd)
                })
                .await
        }
    }
}

async fn configure_child_native(
    native: &mut Session,
    config: &RuntimeOrchestration,
    harness_id: &str,
    model_id: Option<&str>,
    effort: Option<&str>,
) -> anyhow::Result<Option<String>> {
    crate::model_effort::record_session_model_effort_options(native, &config.store, harness_id)
        .await;
    let requested_model = model_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(model_id) = requested_model.as_deref()
        && native.controls().current_model.as_deref() != Some(model_id)
    {
        native
            .set_model(model_id)
            .await
            .map_err(|error| refused(&error, FailureKind::ModelUnavailable))?;
        crate::model_effort::record_session_model_effort_options(native, &config.store, harness_id)
            .await;
    }
    let applied_effort = match effort {
        Some(level) => apply_thought_level_if_available(native, level).await,
        None => false,
    };
    if !applied_effort {
        restore_remembered_thought_level_for_tier(
            native,
            &config.store,
            harness_id,
            requested_model.as_deref(),
            None,
        )
        .await;
    }
    Ok(requested_model)
}
