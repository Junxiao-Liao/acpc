use std::borrow::Cow;
use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::remote_work::BridgeClientMessage;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::connection::{BridgeConnection, connect_request};
use super::controller::{BridgeAction, BridgeReplyChannel};
pub(crate) use super::workspace_index::workspace_files_payload;
use crate::strings::bridge;

const CLOSING_LIMIT: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub(crate) struct BridgeRegistration {
    pub host_origin: String,
    pub bearer_token: String,
    pub logical_session_id: Uuid,
    pub harness: String,
    pub cwd: String,
    pub controls: SessionControls,
    pub runs_swarms: bool,
}

pub(crate) struct BridgeCommand {
    pub action: BridgeAction,
    pub reply: BridgeReplyChannel,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum BridgeStatus {
    Connecting,
    CannotConnect(String),
    Connected,
    Reconnecting,
    AuthFailed,
    Closed,
}

impl BridgeStatus {
    pub(crate) fn label(&self) -> Cow<'static, str> {
        match self {
            Self::Connecting => t!(bridge::STATE_CONNECTING),
            Self::CannotConnect(_) => t!(bridge::STATE_CANNOT_CONNECT),
            Self::Connected => t!(bridge::STATE_CONNECTED),
            Self::Reconnecting => t!(bridge::STATE_RECONNECTING),
            Self::AuthFailed => t!(bridge::STATE_AUTH_FAILED),
            Self::Closed => t!(bridge::STATE_CLOSED),
        }
    }
}

pub(crate) struct LiveBridge {
    pub commands: mpsc::Receiver<BridgeCommand>,
    pub cancel: CancellationToken,
    pub status: watch::Receiver<BridgeStatus>,
    to_host: mpsc::Sender<BridgeClientMessage>,
    connection: JoinHandle<()>,
}

impl LiveBridge {
    pub(crate) async fn close(self) {
        self.cancel.cancel();
        let _ = tokio::time::timeout(CLOSING_LIMIT, self.connection).await;
    }

    pub(crate) fn show_controls(&self, controls: SessionControls) {
        let _ = self
            .to_host
            .try_send(BridgeClientMessage::Controls { controls });
    }

    pub(crate) async fn first_outcome(&mut self) -> BridgeStatus {
        let decided = self
            .status
            .wait_for(|status| *status != BridgeStatus::Connecting)
            .await;
        decided.map_or(BridgeStatus::Closed, |status| status.clone())
    }
}

pub(crate) fn start_bridge(
    registration: BridgeRegistration,
    store: LocalEventStore,
) -> anyhow::Result<LiveBridge> {
    connect_request(&registration)?;
    let (command_sender, commands) = mpsc::channel(32);
    let (replies, outgoing) = mpsc::channel::<BridgeClientMessage>(64);
    let (status_sender, status) = watch::channel(BridgeStatus::Connecting);
    let cancel = CancellationToken::new();
    let to_host = replies.clone();
    let connection = BridgeConnection {
        registration,
        store,
        commands: command_sender,
        replies,
        outgoing,
        status: status_sender,
        cancel: cancel.clone(),
    };
    Ok(LiveBridge {
        commands,
        cancel,
        status,
        to_host,
        connection: tokio::spawn(connection.run()),
    })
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
