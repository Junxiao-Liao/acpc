use crate::failure_details::{show};
use std::time::Duration;

use acpc_protocol::remote_work::BRIDGE_MESSAGE_BYTES;
use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use uuid::Uuid;

const DEADLINE: Duration = Duration::from_secs(10);

pub struct FakeBridgeHost {
    listener: TcpListener,
    pub origin: String,
}

pub struct BridgedWork {
    socket: WebSocketStream<TcpStream>,
    pub authorization: String,
    pub registration: Value,
    received: Vec<Value>,
}

impl FakeBridgeHost {
    pub async fn bind() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("http://{}", listener.local_addr()?);
        Ok(Self { listener, origin })
    }

    pub async fn accept_silently(&self) -> anyhow::Result<TcpStream> {
        let (stream, _) = timeout(DEADLINE, self.listener.accept())
            .await
            .context("no bridge connected")??;
        Ok(stream)
    }

    pub async fn register_work(&self) -> anyhow::Result<BridgedWork> {
        let mut work = self.receive_registration().await?;
        work.confirm_registration().await?;
        Ok(work)
    }

    pub async fn receive_registration(&self) -> anyhow::Result<BridgedWork> {
        let stream = self.accept_silently().await?;
        let mut authorization = String::new();
        let mut socket = tokio_tungstenite::accept_hdr_async_with_config(
            stream,
            |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
                request
                    .headers()
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("")
                    .clone_into(&mut authorization);
                Ok(response)
            },
            Some(WebSocketConfig::default().max_message_size(Some(BRIDGE_MESSAGE_BYTES))),
        )
        .await?;
        let registration = next_message(&mut socket, Instant::now() + DEADLINE).await?;
        anyhow::ensure!(registration["type"] == "register", "{registration}");
        Ok(BridgedWork {
            socket,
            authorization,
            registration,
            received: Vec::new(),
        })
    }
}

impl BridgedWork {
    pub async fn confirm_registration(&mut self) -> anyhow::Result<()> {
        self.send(json!({"type":"registered","work_id":Uuid::new_v4(),"resume_seq":0}))
            .await
    }

    pub async fn confirm_with_larger_messages(&mut self) -> anyhow::Result<()> {
        self.send(json!({
            "type":"registered",
            "work_id":Uuid::new_v4(),
            "resume_seq":0,
            "max_message_bytes":BRIDGE_MESSAGE_BYTES,
        }))
        .await
    }

    pub async fn refuse(mut self, reason: &str) -> anyhow::Result<()> {
        let frame = CloseFrame {
            code: CloseCode::Policy,
            reason: reason.to_owned().into(),
        };
        self.socket.send(Message::Close(Some(frame))).await?;
        Ok(())
    }

    pub async fn wait_unregistered(mut self) -> anyhow::Result<()> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            match timeout_at(deadline, self.socket.next())
                .await
                .context("the bridge stayed connected")?
            {
                Some(Ok(Message::Close(_))) => return Ok(()),
                Some(Ok(_)) => {}
                ended => bail!("the bridge was dropped without closing its work: {ended:?}"),
            }
        }
    }

    pub async fn send(&mut self, message: Value) -> anyhow::Result<()> {
        show("web socket sent", &message.to_string());
        self.socket
            .send(Message::Text(message.to_string().into()))
            .await?;
        Ok(())
    }

    pub async fn request(&mut self, mut message: Value) -> anyhow::Result<Value> {
        let request_id = json!(Uuid::new_v4());
        message["request_id"] = request_id.clone();
        self.send(message.clone()).await?;
        self.wait_for(&format!("a response to {message}"), |received| {
            received["type"] == "response" && received["request_id"] == request_id
        })
        .await
    }

    pub async fn wait_event(&mut self, kind: &str) -> anyhow::Result<Value> {
        let received = self
            .wait_for(&format!("the event {kind}"), |received| {
                received["type"] == "event" && received["event"]["kind"] == kind
            })
            .await?;
        Ok(received["event"].clone())
    }

    pub async fn wait_for(
        &mut self,
        wanted: &str,
        matches: impl Fn(&Value) -> bool,
    ) -> anyhow::Result<Value> {
        if let Some(index) = self.received.iter().position(&matches) {
            return Ok(self.received.remove(index));
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            let message = next_message(&mut self.socket, deadline)
                .await
                .with_context(|| format!("waiting for {wanted}, got {:#?}", self.received))?;
            if matches(&message) {
                return Ok(message);
            }
            self.received.push(message);
        }
    }

    pub async fn next_frame(&mut self) -> anyhow::Result<Message> {
        let frame = timeout(DEADLINE, self.socket.next()).await?;
        Ok(frame.context("the bridge closed")??)
    }

    pub async fn wait_closed(mut self) -> anyhow::Result<()> {
        let deadline = Instant::now() + DEADLINE;
        while next_message(&mut self.socket, deadline).await.is_ok() {}
        anyhow::ensure!(Instant::now() < deadline, "the bridge stayed connected");
        Ok(())
    }
}

async fn next_message(
    socket: &mut WebSocketStream<TcpStream>,
    deadline: Instant,
) -> anyhow::Result<Value> {
    loop {
        match timeout_at(deadline, socket.next())
            .await
            .context("the bridge sent nothing more")?
        {
            Some(Ok(Message::Text(text))) => {
                show("web socket received", &text);
                return Ok(serde_json::from_str(&text)?);
            }
            Some(Ok(Message::Close(frame))) => bail!("the bridge closed: {frame:?}"),
            Some(Err(error)) => bail!("the bridge failed: {error}"),
            None => bail!("the bridge closed without saying so"),
            Some(Ok(_)) => {}
        }
    }
}
