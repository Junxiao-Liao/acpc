use std::sync::Arc;

use super::{
    ActiveOrchestration, AgentSlots, DelegationChannel, OrchestrationConfig, OrchestrationSession,
    PreparedRoot, RuntimeOrchestration, Session, SubagentControl, Tier, first_prompt, role_prompt,
};
use crate::orchestration::boards::{Boards, swarm_prompt};
use crate::research::AddedText;

pub(crate) async fn runtime_orchestration(
    config: OrchestrationConfig<'_>,
    logical_session_id: &str,
    slots: AgentSlots,
) -> RuntimeOrchestration {
    let delegation_timeout_secs = config
        .store
        .load_settings()
        .await
        .map_or_default(|settings| settings.delegation_timeout_secs)
        .min(acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS);
    RuntimeOrchestration {
        registry: config.registry.clone(),
        store: config.store.clone(),
        local_cwd: config.local_cwd.to_path_buf(),
        logical_session_id: logical_session_id.to_owned(),
        active: config.active.clone(),
        delegation_timeout_secs,
        root_scope: logical_session_id.to_owned(),
        slots,
        research: None,
        elsewhere: None,
        boards: None,
        board_of_turn: None,
    }
}

impl OrchestrationSession {
    pub(crate) fn with_boards(boards: Boards) -> Self {
        Self {
            boards: Some(boards),
            ..Self::default()
        }
    }

    pub(super) async fn prepare_root(
        &mut self,
        lead: &mut Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        root_scope: &str,
        swarm: bool,
    ) -> anyhow::Result<PreparedRoot> {
        let control = self.control_for(lead).await?;
        self.control = Some(control.clone());
        let slots = self
            .slots
            .get_or_insert_with(|| AgentSlots::start(config.store.clone()))
            .clone();
        let boards = self
            .boards
            .get_or_insert_with(|| Boards::new(config.store.clone(), root_scope))
            .clone();
        let board_of_turn = if swarm {
            Some(boards.open_for_swarm().await?)
        } else {
            None
        };
        let text = &match &board_of_turn {
            Some(board) => swarm_prompt(board, text)?,
            None => text.to_owned(),
        };
        let runtime = RuntimeOrchestration {
            boards: Some(boards),
            board_of_turn,
            ..runtime_orchestration(config, root_scope, slots).await
        };
        if let Some(delegation) = lead.delegation.as_mut() {
            delegation.delegation_policy = config.active.delegation_policy;
        }
        let new_instructions = self.new_instructions(lead, config.active)?;
        let prompt = match new_instructions.as_deref() {
            Some(instructions) => first_prompt(instructions, text)?,
            None => text.clone(),
        };
        let fallback_enabled = lead
            .delegation
            .as_ref()
            .is_none_or(|delegation| delegation.channel != DelegationChannel::Mcp);
        Ok(PreparedRoot {
            control,
            runtime,
            prompt,
            fallback_enabled,
            new_instructions,
            added_text: Arc::new(AddedText::new_orchestration()),
        })
    }

    pub(crate) async fn ensure_control(
        &mut self,
        lead: &Session,
    ) -> anyhow::Result<SubagentControl> {
        let control = self.control_for(lead).await?;
        self.control = Some(control.clone());
        Ok(control)
    }

    pub(super) async fn control_for(&mut self, lead: &Session) -> anyhow::Result<SubagentControl> {
        if let Some(control) = lead.delegation_control() {
            if self
                .control
                .as_ref()
                .is_some_and(|existing| !existing.same_control(&control))
                && let Some(old) = self.control.take()
            {
                old.shutdown_children().await;
            }
            return Ok(control);
        }
        Ok(self
            .control
            .get_or_insert_with(SubagentControl::new)
            .clone())
    }

    fn new_instructions(
        &self,
        lead: &Session,
        active: &ActiveOrchestration,
    ) -> anyhow::Result<Option<String>> {
        let (instructions, told) = match lead.delegation.as_ref() {
            Some(delegation) => (
                delegation.current_instructions(active)?,
                (!delegation.bootstrap_pending).then_some(&delegation.instructions),
            ),
            None => (
                role_prompt(Tier::Lead, active, DelegationChannel::Fallback, "")?,
                self.told_instructions.as_ref(),
            ),
        };
        Ok((told != Some(&instructions)).then_some(instructions))
    }

    pub(super) fn remember_instructions(&mut self, lead: &mut Session, instructions: String) {
        match lead.delegation.as_mut() {
            Some(delegation) => {
                delegation.instructions = instructions;
                delegation.bootstrap_pending = false;
            }
            None => self.told_instructions = Some(instructions),
        }
    }
}
