#![expect(
    clippy::await_holding_invalid_type,
    reason = "a prompt or change is admitted as a whole, so closing the session waits for it"
)]

use std::path::PathBuf;
use std::sync::Arc;

use rust_i18n::t;
use tokio::sync::oneshot;

use super::LiveSession;
use super::admission::{Admission, DesiredMode};
use super::strings::{
    ACTION_HARNESS, ACTION_MODE, ACTION_MODEL, ACTION_THOUGHT_LEVEL, MODE_ID_EMPTY,
    SESSION_CANNOT_CHANGE, SESSION_CLOSED_DURING_CHANGE, SESSION_NOT_LOCAL,
};
use super::switch_request::{ModelConfigRequest, ModelConfigRequestKind, SwitchRequest};
use super::waiting_changes::{HarnessChange, SettingsInEffect, WaitingChange};
use crate::registry::Registry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingChange {
    InEffect,
    AfterThisTurn,
}

type Outcome = oneshot::Receiver<anyhow::Result<()>>;

impl LiveSession {
    pub async fn switch_local_harness(
        &self,
        registry: Arc<Registry>,
        cwd: PathBuf,
        target: String,
    ) -> anyhow::Result<SettingChange> {
        let requests = self
            .inner
            .switch_requests
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!(t!(SESSION_NOT_LOCAL).to_string()))?;
        let _ = registry.harness(&target)?;
        let change = HarnessChange {
            registry,
            cwd,
            target,
        };
        let send = |reply| {
            let change = change.clone();
            requests.try_send(SwitchRequest { change, reply }).is_ok()
        };
        match self.request_while_idle(ACTION_HARNESS, send).await? {
            Some(outcome) => self.changed(ACTION_HARNESS, outcome).await,
            None => {
                let change = WaitingChange::Harness(change);
                Box::pin(self.change_after_this_turn(ACTION_HARNESS, change)).await
            }
        }
    }

    pub async fn set_model(&self, model_id: String) -> anyhow::Result<SettingChange> {
        let kind = ModelConfigRequestKind::SelectModel(model_id.clone());
        match self.request_model_config(ACTION_MODEL, kind).await? {
            Some(outcome) => self.changed(ACTION_MODEL, outcome).await,
            None => {
                let change = WaitingChange::Model(model_id);
                Box::pin(self.change_after_this_turn(ACTION_MODEL, change)).await
            }
        }
    }

    pub async fn set_thought_level(&self, level: String) -> anyhow::Result<SettingChange> {
        let kind = ModelConfigRequestKind::SetThoughtLevel(level.clone());
        match self
            .request_model_config(ACTION_THOUGHT_LEVEL, kind)
            .await?
        {
            Some(outcome) => self.changed(ACTION_THOUGHT_LEVEL, outcome).await,
            None => {
                let change = WaitingChange::ThoughtLevel(level);
                Box::pin(self.change_after_this_turn(ACTION_THOUGHT_LEVEL, change)).await
            }
        }
    }

    pub async fn set_mode(&self, mode_id: String) -> anyhow::Result<SettingChange> {
        let mode_id = mode_id.trim().to_owned();
        anyhow::ensure!(!mode_id.is_empty(), t!(MODE_ID_EMPTY).to_string());
        let kind = ModelConfigRequestKind::SetMode(mode_id.clone());
        if let Some(outcome) = self.request_model_config(ACTION_MODE, kind).await? {
            return self.changed(ACTION_MODE, outcome).await;
        }
        let shared = &self.inner.shared;
        let (policy, harness_must_change) = {
            let controls = shared.controls.read().await;
            self.inner
                .broker
                .set_native_auto(controls.supports_native_auto_mode());
            (
                controls.classify_mode(&mode_id),
                controls.changes_harness_mode(&mode_id),
            )
        };
        self.inner.broker.set_policy(policy).await;
        *shared.desired_mode.lock().await = DesiredMode {
            mode: Some(mode_id),
            pending: true,
        };
        Ok(if harness_must_change {
            SettingChange::AfterThisTurn
        } else {
            SettingChange::InEffect
        })
    }

    async fn request_model_config(
        &self,
        action: &'static str,
        kind: ModelConfigRequestKind,
    ) -> anyhow::Result<Option<Outcome>> {
        let requests = &self.inner.model_config_requests;
        self.request_while_idle(action, |reply| {
            requests
                .try_send(ModelConfigRequest { kind, reply })
                .is_ok()
        })
        .await
    }

    async fn request_while_idle(
        &self,
        action: &'static str,
        send: impl FnOnce(oneshot::Sender<anyhow::Result<()>>) -> bool,
    ) -> anyhow::Result<Option<Outcome>> {
        let Some(mut admission) = self.admission_while_open().await else {
            return Err(cannot_change(action));
        };
        if admission.switching || !self.inner.queue.is_idle().await {
            return Ok(None);
        }
        let (reply, outcome) = oneshot::channel();
        anyhow::ensure!(send(reply), cannot_change(action));
        admission.switching = true;
        Ok(Some(outcome))
    }

    async fn change_after_this_turn(
        &self,
        action: &'static str,
        change: WaitingChange,
    ) -> anyhow::Result<SettingChange> {
        let inner = &self.inner;
        let binding = inner.store.latest_binding(inner.logical_session_id).await?;
        let Some(mut admission) = self.admission_while_open().await else {
            return Err(cannot_change(action));
        };
        let before = admission.waiting_changes.settings();
        let now = SettingsInEffect {
            harness_id: &binding.harness_id,
            controls: &*inner.shared.controls.read().await,
        };
        admission.waiting_changes.add(change, &now);
        if admission.waiting_changes.settings() != before {
            self.announce_waiting_changes(&admission).await?;
        }
        inner.shared.notify.notify_one();
        Ok(if admission.waiting_changes.is_empty() {
            SettingChange::InEffect
        } else {
            SettingChange::AfterThisTurn
        })
    }

    async fn changed(
        &self,
        action: &'static str,
        outcome: Outcome,
    ) -> anyhow::Result<SettingChange> {
        let answer = async {
            outcome.await.map_err(|_| {
                anyhow::anyhow!(t!(SESSION_CLOSED_DURING_CHANGE, action = t!(action)).to_string())
            })?
        };
        self.inner.store.unless_storage_fails(answer).await?;
        Ok(SettingChange::InEffect)
    }

    async fn announce_waiting_changes(&self, admission: &Admission) -> anyhow::Result<()> {
        let event = admission.waiting_changes.event();
        let store = &self.inner.store;
        let written = store
            .start_append(self.inner.logical_session_id, vec![event])
            .await?;
        store.see_written(written, |_| {}).await;
        Ok(())
    }
}

fn cannot_change(action: &'static str) -> anyhow::Error {
    anyhow::anyhow!(t!(SESSION_CANNOT_CHANGE, action = t!(action)).to_string())
}
