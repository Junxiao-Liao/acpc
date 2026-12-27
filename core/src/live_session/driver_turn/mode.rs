use serde_json::{Value, json};
use uuid::Uuid;

use super::{ACTION_MODE, CHANGE_FAILED, DriverInput, Event, Session, t};
use crate::approvals::DecisionBroker;
use crate::live_session::admission::{DesiredMode, Shared};
use crate::local_events::LocalEventStore;
use crate::session_notice::session_notice;

#[expect(
    clippy::await_holding_invalid_type,
    reason = "the mode and the approval policy that belongs to it change together"
)]
pub(in crate::live_session) async fn follow_lead_update(
    shared: &Shared,
    broker: &DecisionBroker,
    update: Value,
) -> Vec<Value> {
    let kind = update.get("sessionUpdate").and_then(Value::as_str);
    let reports_mode = kind == Some("current_mode_update");
    let reports_options = kind == Some("config_option_update");
    if !reports_mode
        && !reports_options
        && !matches!(
            kind,
            Some("available_commands_update" | "current_model_update")
        )
    {
        return vec![update];
    }
    let entered = apply_lead_controls(shared, &update).await;
    let mut in_force = shared.desired_mode.lock().await;
    if let Some(mode) = entered.filter(|_| !in_force.pending) {
        let policy = shared.controls.read().await.classify_mode(&mode);
        broker.follow_harness_policy(policy).await;
        in_force.mode = Some(mode);
    }
    match in_force.mode.as_deref().map(mode_update) {
        Some(shown) if reports_mode => vec![shown],
        Some(shown) if reports_options => vec![update, shown],
        _ => vec![update],
    }
}

async fn apply_lead_controls(shared: &Shared, update: &Value) -> Option<String> {
    let mut controls = shared.controls.write().await;
    let before = controls.current_mode().map(str::to_owned);
    controls.apply_session_update(update);
    controls
        .current_mode()
        .filter(|mode| before.as_deref() != Some(mode))
        .map(str::to_owned)
}

pub(in crate::live_session) fn mode_update(mode: &str) -> Value {
    json!({
        "sessionUpdate": "current_mode_update",
        "currentModeId": mode,
    })
}

pub(in crate::live_session) struct ModeOwner<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub shared: &'a Shared,
    pub broker: &'a DecisionBroker,
}

impl ModeOwner<'_> {
    pub(in crate::live_session) async fn adopt_changed_mode(&self, session: &Session) {
        self.adopt_mode(session).await;
        if let Some(notice) = session.looser_mode_event() {
            self.record(notice).await;
        }
    }

    async fn adopt_mode(&self, session: &Session) {
        let mode = session.mode_in_effect().map(str::to_owned);
        *self.shared.desired_mode.lock().await = DesiredMode {
            mode: mode.clone(),
            pending: false,
        };
        self.broker
            .set_native_auto(session.controls().supports_native_auto_mode());
        self.broker.set_policy(session.decision_policy()).await;
        if let Some(mode) = mode {
            let update = mode_update(&mode);
            self.record(Event::AgentUpdate { update }).await;
        }
    }

    async fn record(&self, event: Event) {
        let _ = self
            .store
            .enqueue_update(self.logical_session_id, event)
            .await;
    }
}

pub(in crate::live_session) async fn apply_deferred_mode(
    session: &mut Session,
    input: &DriverInput,
) {
    let desired = input.shared.desired_mode.lock().await.clone();
    let Some(desired) = desired.mode.filter(|_| desired.pending) else {
        return;
    };
    let owner = input.mode_owner();
    let result = session.set_mode(&desired).await;
    *input.shared.controls.write().await = session.controls().clone();
    let Err(error) = result else {
        owner.adopt_changed_mode(session).await;
        return;
    };
    crate::diagnostics::log_error(
        "live_session",
        "mode_change_failed",
        format!("deferred mode change failed: {error:#}"),
        &crate::diagnostics::LogFields::new().session(input.logical_session_id.to_string()),
    );
    owner.adopt_mode(session).await;
    let update = session_notice(t!(CHANGE_FAILED, action = t!(ACTION_MODE), error = error));
    owner.record(Event::AgentUpdate { update }).await;
}
