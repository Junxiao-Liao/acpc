use std::path::PathBuf;
use std::sync::Arc;

use acpc_core::diagnostics::redact_secrets;
use acpc_core::{LiveSession, LocalEventStore, SettingChange};
use acpc_protocol::remote_work::BridgeClientMessage;
use rust_i18n::t;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::SessionBgResult;
use crate::remote_bridge::{error_payload, reply_bridge};
use crate::strings::app;

pub(crate) struct SwitchHarnessRequest {
    pub op_id: u64,
    pub live: LiveSession,
    pub local_cwd: PathBuf,
    pub target: String,
    pub requested_by: SwitchRequester,
}

pub(crate) enum SwitchRequester {
    Bridge(mpsc::Sender<BridgeClientMessage>, Uuid),
    ConnectScreen,
}

pub(crate) async fn switch_live_harness(
    store: &LocalEventStore,
    live: &LiveSession,
    local_cwd: PathBuf,
    target: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<SettingChange> {
    let registry = Arc::new(store.load_registry().await?);
    let switch = live.switch_local_harness(registry, local_cwd, target.to_owned());
    cancel
        .run_until_cancelled(switch)
        .await
        .ok_or_else(|| anyhow::anyhow!(t!(app::SWITCH_CANCELLED).into_owned()))?
}

pub(crate) fn spawn_switch_harness(
    store: LocalEventStore,
    req: SwitchHarnessRequest,
    cancel: CancellationToken,
    tx: mpsc::UnboundedSender<SessionBgResult>,
) {
    let SwitchHarnessRequest {
        op_id,
        live,
        local_cwd,
        target,
        requested_by,
    } = req;
    tokio::spawn(async move {
        let outcome = switch_live_harness(&store, &live, local_cwd, &target, &cancel)
            .await
            .map_err(|error| redact_secrets(&format!("{error:#}")));
        let becomes_default = matches!(requested_by, SwitchRequester::ConnectScreen);
        if let SwitchRequester::Bridge(reply, request_id) = requested_by {
            if outcome.is_ok() {
                let _ = reply
                    .send(BridgeClientMessage::Controls {
                        controls: live.controls().await,
                    })
                    .await;
            }
            let (ok, payload) = match &outcome {
                Ok(_) => (true, serde_json::json!({"harness": target})),
                Err(error) => (false, error_payload(error)),
            };
            reply_bridge(&reply, request_id, ok, payload).await;
        }
        if outcome.is_ok() || !cancel.is_cancelled() {
            let _ = tx.send(SessionBgResult::Switched {
                op_id,
                target,
                becomes_default,
                outcome,
            });
        }
    });
}
