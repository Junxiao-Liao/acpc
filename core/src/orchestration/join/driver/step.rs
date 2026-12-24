use super::{
    ActiveOrchestration, DelegationChannel, OrchestrationConfig, OrchestrationSession,
    OrchestrationTier, PreparedRoot, RuntimeOrchestration, Session, SubagentControl, first_prompt,
    role_prompt,
};

impl OrchestrationSession {
    pub(super) async fn prepare_root(
        &mut self,
        lead: &Session,
        config: OrchestrationConfig<'_>,
        text: &str,
        root_scope: &str,
    ) -> anyhow::Result<PreparedRoot> {
        let control = self.control_for(lead).await?;
        self.control = Some(control.clone());
        let delegation_timeout_secs = config
            .store
            .load_settings()
            .await
            .map_or_else(
                |_| crate::registry::default_delegation_timeout_secs(),
                |settings| settings.delegation_timeout_secs,
            )
            .clamp(1, acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS);
        let runtime = RuntimeOrchestration {
            registry: config.registry.clone(),
            store: config.store.clone(),
            local_cwd: config.local_cwd.to_path_buf(),
            logical_session_id: root_scope.to_owned(),
            active: config.active.clone(),
            delegation_timeout_secs,
            approval_mode: config.approval_mode.map(str::to_owned),
            root_scope: root_scope.to_owned(),
        };
        let (prompt, bootstrap_attempt) = self.root_prompt(lead, config.active, text)?;
        let fallback_enabled = lead
            .delegation
            .as_ref()
            .is_none_or(|delegation| delegation.channel != DelegationChannel::Mcp);
        Ok(PreparedRoot {
            control,
            runtime,
            prompt,
            fallback_enabled,
            bootstrap_attempt,
        })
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

    pub(super) fn root_prompt(
        &mut self,
        lead: &Session,
        active: &ActiveOrchestration,
        text: &str,
    ) -> anyhow::Result<(String, bool)> {
        if self.root_bootstrapped {
            return Ok((text.to_owned(), false));
        }
        self.root_bootstrapped = true;
        let instructions = match lead.delegation.as_ref() {
            Some(delegation) if delegation.bootstrap_pending => delegation.instructions.clone(),
            Some(_) => String::new(),
            None => role_prompt(
                OrchestrationTier::Lead,
                active,
                DelegationChannel::Fallback,
                "",
            )?,
        };
        let prompt = if instructions.is_empty() {
            text.to_owned()
        } else {
            first_prompt(&instructions, text)?
        };
        Ok((prompt, true))
    }
}
