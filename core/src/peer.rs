use std::time::Duration;

use acpc_protocol::rpc::{self, RpcMessage};
use anyhow::anyhow;
use serde_json::Value;
use tokio::time::timeout;

use crate::remote_connection::RemoteConnection;
use crate::transport::WireTransport;

pub struct Peer {
    io: WireTransport,
    next_id: u64,
}

impl Peer {
    pub fn new(io: WireTransport) -> Self {
        Self { io, next_id: 0 }
    }

    pub async fn start_request(&mut self, method: &str, params: Value) -> anyhow::Result<u64> {
        let id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| anyhow!("request id overflow"))?;
        let message = rpc::request(id, method, params);
        self.send(message).await?;
        self.next_id = id;
        Ok(id)
    }

    pub async fn receive(&mut self) -> anyhow::Result<RpcMessage> {
        match self.io.incoming.recv().await {
            Some(Ok(value)) => rpc::parse(value).map_err(anyhow::Error::msg),
            Some(Err(error)) => Err(error),
            None => Err(anyhow!("harness connection closed")),
        }
    }

    pub async fn send(&self, message: Value) -> anyhow::Result<()> {
        self.io
            .outgoing
            .send(message)
            .await
            .map_err(|_| anyhow!("harness connection closed"))
    }

    pub async fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.call_with_updates(method, params, |_, _| -> anyhow::Result<()> { Ok(()) })
            .await
    }

    pub(crate) async fn call_with_updates(
        &mut self,
        method: &str,
        params: Value,
        mut update: impl FnMut(&str, &Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<Value> {
        let result = timeout(Duration::from_secs(30), async {
            let id = self.start_request(method, params).await?;
            let expected_id = Value::from(id);
            loop {
                match self.receive().await? {
                    RpcMessage::Response { id, outcome } if id == expected_id => {
                        return outcome
                            .map_err(|error| anyhow!("agent returned error code {}", error.code));
                    }
                    RpcMessage::Response { .. } => {}
                    RpcMessage::Notification { method, params } => update(&method, &params)?,
                    RpcMessage::Request { id, method, .. } => {
                        reject_agent_request(self, id, &method).await?;
                    }
                }
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => Err(anyhow!("request timed out")),
        }
    }

    pub(crate) fn remote(&self) -> Option<&RemoteConnection> {
        self.io.remote.as_ref()
    }

    pub(crate) async fn wait_remote_closed(&self) {
        if self.io.remote.is_some() {
            self.io.outgoing.closed().await;
        } else {
            std::future::pending::<()>().await;
        }
    }

    pub async fn shutdown(self) {
        let WireTransport {
            outgoing,
            incoming,
            shutdown,
            ..
        } = self.io;
        drop(incoming);
        drop(outgoing);
        let _ = shutdown.await;
    }
}

pub async fn reject_agent_request(peer: &Peer, id: Value, method: &str) -> anyhow::Result<()> {
    let reply = if method == "session/request_permission" {
        acpc_protocol::rpc::result(id, serde_json::json!({"outcome":{"outcome":"cancelled"}}))
    } else {
        acpc_protocol::rpc::error(id, -32601, "Method not supported")
    };
    peer.send(reply).await
}
