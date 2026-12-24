use acpc_core::LocalEventStore;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::remote_work::BridgeClientMessage;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::connection::{BridgeConnection, connect_registered};
use super::controller::{BridgeAction, BridgeReplyChannel};
pub(crate) use super::workspace_index::workspace_files_payload;

#[derive(Clone)]
pub(crate) struct BridgeRegistration {
    pub host_origin: String,
    pub bearer_token: String,
    pub logical_session_id: Uuid,
    pub title: String,
    pub harness: String,
    pub cwd: String,
    pub controls: SessionControls,
}

pub(crate) struct BridgeCommand {
    pub action: BridgeAction,
    pub reply: BridgeReplyChannel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BridgeStatus {
    Connected,
    Reconnecting,
    AuthFailed,
}

pub(crate) struct LiveBridge {
    pub commands: mpsc::Receiver<BridgeCommand>,
    pub cancel: CancellationToken,
    pub status: watch::Receiver<BridgeStatus>,
}

pub(crate) async fn start_bridge(
    registration: BridgeRegistration,
    store: LocalEventStore,
) -> anyhow::Result<LiveBridge> {
    let stream = connect_registered(&registration).await?;
    let (command_sender, commands) = mpsc::channel(32);
    let (replies, outgoing) = mpsc::channel::<BridgeClientMessage>(64);
    let (status_sender, status) = watch::channel(BridgeStatus::Connected);
    let cancel = CancellationToken::new();
    let connection = BridgeConnection {
        registration,
        store,
        commands: command_sender,
        replies,
        outgoing,
        status: status_sender,
        cancel: cancel.clone(),
    };
    tokio::spawn(connection.run(stream));
    Ok(LiveBridge {
        commands,
        cancel,
        status,
    })
}

pub(crate) async fn recv_bridge(bridge: &mut Option<LiveBridge>) -> Option<BridgeCommand> {
    match bridge {
        Some(active) => active.commands.recv().await,
        None => std::future::pending().await,
    }
}

pub(crate) async fn reply_bridge(
    reply: &mpsc::Sender<BridgeClientMessage>,
    request_id: Uuid,
    ok: bool,
    payload: Value,
) {
    let _ = reply
        .send(BridgeClientMessage::Response {
            request_id,
            ok,
            payload,
        })
        .await;
}

pub(crate) fn error_payload(message: &str) -> Value {
    json!({"error": message})
}
