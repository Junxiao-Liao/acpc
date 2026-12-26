use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::remote_work::{BRIDGE_MESSAGE_BYTES, BridgeClientMessage, BridgeServerMessage};
use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until, timeout};
use uuid::Uuid;

use crate::hosted_auth::{self, HostedAuth};
use crate::remote_works::history::BridgeEventRejection;
use crate::remote_works::store::{BridgedRegistration, BridgedState, RemoteWorks};
use crate::remote_works::stored_event::{BridgeInput, BridgedEvent};
use crate::remote_works::strings::UNREADABLE_REGISTRATION;
use crate::{ApiError, localized_text};

const SILENCE_OF_A_LOST_COMPUTER: Duration = Duration::from_secs(180);
const QUIET_AFTER_REPLAY: Duration = Duration::from_secs(1);
const LONGEST_CLOSE_REASON: usize = 123;

pub(super) async fn connect_bridge(
    State(auth): State<HostedAuth>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let owner = hosted_auth::authenticated_email(&auth, &headers).await?;
    Ok(upgrade
        .max_message_size(BRIDGE_MESSAGE_BYTES)
        .max_frame_size(BRIDGE_MESSAGE_BYTES)
        .on_upgrade(move |socket| run_bridge_socket(auth, owner, socket)))
}

struct Bridge {
    auth: HostedAuth,
    owner: String,
    id: Uuid,
    state: Arc<BridgedState>,
    replay: Replay,
}

#[derive(Clone, Copy)]
enum Replay {
    UntilEvent(i64),
    UntilQuiet(Instant),
    Finished,
}

enum BridgeEnd {
    ClosedByComputer,
    Lost,
}

async fn run_bridge_socket(auth: HostedAuth, owner: String, mut socket: WebSocket) {
    let Some(Ok(Message::Text(first))) = socket.next().await else {
        return;
    };
    let (outbound, mut commands) = mpsc::channel::<BridgeServerMessage>(32);
    let (id, resume_seq, state, replay) = match register(&auth, &owner, &first, outbound).await {
        Ok(registered) => registered,
        Err(ApiError(_, reason)) => {
            refuse(socket, reason).await;
            return;
        }
    };
    let mut bridge = Bridge {
        auth,
        owner,
        id,
        state,
        replay,
    };
    bridge.follow_replay(resume_seq).await;
    let (mut sink, mut stream) = socket.split();
    let end = bridge.serve(&mut sink, &mut stream, &mut commands).await;
    drop(commands);
    let works = &bridge.auth.remote_works;
    match end {
        BridgeEnd::ClosedByComputer => {
            works
                .unregister_bridged(&bridge.owner, id, &bridge.state)
                .await;
        }
        BridgeEnd::Lost => {
            works
                .disconnect_bridged(&bridge.owner, id, &bridge.state)
                .await;
        }
    }
}

async fn register(
    auth: &HostedAuth,
    owner: &str,
    first: &str,
    outbound: mpsc::Sender<BridgeServerMessage>,
) -> Result<(Uuid, i64, Arc<BridgedState>, Replay), ApiError> {
    let Ok(BridgeClientMessage::Register {
        id,
        title,
        harness,
        computer,
        cwd,
        controls,
        capabilities,
        head,
    }) = serde_json::from_str(first)
    else {
        return Err(ApiError(StatusCode::BAD_REQUEST, UNREADABLE_REGISTRATION));
    };
    let (state, resume_seq) = auth
        .remote_works
        .register_bridged(BridgedRegistration {
            owner: owner.to_owned(),
            id,
            title,
            harness,
            computer,
            cwd,
            controls,
            controls_bytes: first.len(),
            capabilities,
            outbound,
        })
        .await?;
    let replay = head.map_or_else(
        || Replay::UntilQuiet(Instant::now() + QUIET_AFTER_REPLAY),
        Replay::UntilEvent,
    );
    Ok((id, resume_seq, state, replay))
}

async fn refuse(mut socket: WebSocket, reason: &'static str) {
    let reason = localized_text(reason);
    let end = reason.floor_char_boundary(LONGEST_CLOSE_REASON);
    let frame = CloseFrame {
        code: close_code::POLICY,
        reason: reason.get(..end).unwrap_or_default().into(),
    };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

impl Bridge {
    async fn serve(
        &mut self,
        sink: &mut SplitSink<WebSocket, Message>,
        stream: &mut SplitStream<WebSocket>,
        commands: &mut mpsc::Receiver<BridgeServerMessage>,
    ) -> BridgeEnd {
        let mut heard_at = Instant::now();
        loop {
            let quiet_at = match self.replay {
                Replay::UntilQuiet(quiet_at) => Some(quiet_at),
                Replay::UntilEvent(_) | Replay::Finished => None,
            };
            let flow = tokio::select! {
                Some(command) = commands.recv() => send_command(sink, &command).await,
                incoming = stream.next() => {
                    heard_at = Instant::now();
                    self.receive(sink, incoming).await
                }
                () = sleep_until(quiet_at.unwrap_or(heard_at)), if quiet_at.is_some() => {
                    self.replay = Replay::Finished;
                    self.push_open_decisions().await;
                    ControlFlow::Continue(())
                }
                () = sleep_until(heard_at + SILENCE_OF_A_LOST_COMPUTER) => {
                    ControlFlow::Break(BridgeEnd::Lost)
                }
            };
            if let ControlFlow::Break(end) = flow {
                return end;
            }
        }
    }

    async fn receive(
        &mut self,
        sink: &mut SplitSink<WebSocket, Message>,
        incoming: Option<Result<Message, axum::Error>>,
    ) -> ControlFlow<BridgeEnd> {
        match incoming {
            Some(Ok(Message::Text(text))) => self.receive_text(&text).await,
            Some(Ok(Message::Ping(data))) => send(sink, Message::Pong(data)).await,
            Some(Ok(Message::Close(_))) => ControlFlow::Break(BridgeEnd::ClosedByComputer),
            Some(Err(_)) | None => ControlFlow::Break(BridgeEnd::Lost),
            Some(Ok(_)) => ControlFlow::Continue(()),
        }
    }

    async fn receive_text(&mut self, text: &str) -> ControlFlow<BridgeEnd> {
        let accepted = match BridgeInput::read(text) {
            BridgeInput::Event(event) => self.receive_event(event).await,
            BridgeInput::Message(BridgeClientMessage::Controls { controls }) => self
                .auth
                .remote_works
                .update_bridged_controls(&self.owner, self.id, &self.state, controls, text.len())
                .await
                .is_ok(),
            BridgeInput::Message(BridgeClientMessage::Response {
                request_id,
                ok,
                payload,
            }) => {
                RemoteWorks::complete_bridged_response(&self.state, request_id, ok, payload).await;
                true
            }
            BridgeInput::Message(_) | BridgeInput::Unreadable => true,
        };
        if accepted {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(BridgeEnd::Lost)
        }
    }

    async fn receive_event(&mut self, event: BridgedEvent) -> bool {
        let pushed = self
            .auth
            .remote_works
            .push_bridged_event(&self.owner, self.id, &self.state, event)
            .await;
        match pushed {
            Ok(head) => {
                self.follow_replay(head).await;
                true
            }
            Err(rejection) => rejection == BridgeEventRejection::Duplicate,
        }
    }

    async fn follow_replay(&mut self, received: i64) {
        self.replay = match self.replay {
            Replay::UntilQuiet(_) => Replay::UntilQuiet(Instant::now() + QUIET_AFTER_REPLAY),
            Replay::UntilEvent(head) if received < head => return,
            Replay::UntilEvent(_) | Replay::Finished => Replay::Finished,
        };
        if matches!(self.replay, Replay::Finished) {
            self.push_open_decisions().await;
        }
    }

    async fn push_open_decisions(&self) {
        self.auth
            .remote_works
            .push_open_decisions(&self.owner, self.id, self.auth.web_push.as_ref())
            .await;
    }
}

async fn send_command(
    sink: &mut SplitSink<WebSocket, Message>,
    command: &BridgeServerMessage,
) -> ControlFlow<BridgeEnd> {
    if let Ok(encoded) = serde_json::to_string(command) {
        send(sink, Message::Text(encoded.into())).await?;
    }
    if matches!(command, BridgeServerMessage::Close) {
        ControlFlow::Break(BridgeEnd::Lost)
    } else {
        ControlFlow::Continue(())
    }
}

async fn send(
    sink: &mut SplitSink<WebSocket, Message>,
    message: Message,
) -> ControlFlow<BridgeEnd> {
    match timeout(SILENCE_OF_A_LOST_COMPUTER, sink.send(message)).await {
        Ok(Ok(())) => ControlFlow::Continue(()),
        _ => ControlFlow::Break(BridgeEnd::Lost),
    }
}
