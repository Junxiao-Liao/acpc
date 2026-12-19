use std::time::Duration;

use acpc_protocol::rpc::{self, RpcError, RpcMessage};
use anyhow::anyhow;
use serde_json::Value;
use tokio::time::timeout;

use crate::diagnostics::{LogFields, StderrCapture, WireTracer, log_error};
use crate::transport::WireTransport;

pub struct Peer {
    io: WireTransport,
    next_id: u64,
    trace: Option<WireTracer>,
}

impl Peer {
    pub fn new(io: WireTransport) -> Self {
        Self {
            io,
            next_id: 0,
            trace: WireTracer::new(),
        }
    }

    pub fn stderr(&self) -> &StderrCapture {
        &self.io.stderr
    }

    pub fn bind_trace_session(&self, session_id: &str) {
        if let Some(trace) = self.trace.as_ref() {
            trace.bind_session(session_id);
        }
    }

    fn enrich(&self, error: anyhow::Error) -> anyhow::Error {
        let tail = self.io.stderr.tail(crate::diagnostics::REPORT_TAIL_LINES);
        if tail.trim().is_empty() || format!("{error:#}").contains("harness stderr tail:") {
            error
        } else {
            anyhow!(
                "{error:#}
harness stderr tail:\n{tail}"
            )
        }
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
            Some(Ok(value)) => {
                if let Some(trace) = self.trace.as_ref() {
                    trace.log_frame("in", &value);
                }
                rpc::parse(value).map_err(anyhow::Error::msg)
            }
            Some(Err(error)) => Err(self.enrich(error)),
            None => Err(self.enrich(anyhow!("harness connection closed"))),
        }
    }

    pub async fn send(&self, message: Value) -> anyhow::Result<()> {
        if let Some(trace) = self.trace.as_ref() {
            trace.log_frame("out", &message);
        }
        self.io
            .outgoing
            .send(message)
            .await
            .map_err(|_| self.enrich(anyhow!("harness connection closed")))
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
                        return outcome.map_err(|error| {
                            let rendered = format_rpc_error(&error);
                            log_error(
                                "acp",
                                "rpc_error",
                                rendered.clone(),
                                LogFields::new().details(serde_json::json!({
                                    "method": method,
                                    "code": error.code,
                                    "data": error.data,
                                })),
                            );
                            anyhow!(rendered)
                        });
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
            Ok(result) => result.map_err(|error| self.enrich(error)),
            Err(_) => Err(self.enrich(anyhow!("request timed out"))),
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

pub fn format_rpc_error(error: &RpcError) -> String {
    let base = format!(
        "agent returned error code {}: {}",
        error.code, error.message
    );
    let Some(data) = error.data.as_ref().filter(|data| !data.is_null()) else {
        return base;
    };
    let rendered = serde_json::to_string(data).unwrap_or_else(|_| "<unserializable>".to_owned());
    let bounded: String = rendered.chars().take(400).collect();
    let suffix = if rendered.chars().count() > 400 {
        "…"
    } else {
        ""
    };
    format!("{base} (data: {bounded}{suffix})")
}

pub async fn reject_agent_request(peer: &Peer, id: Value, method: &str) -> anyhow::Result<()> {
    let reply = if method == "session/request_permission" {
        acpc_protocol::rpc::result(id, serde_json::json!({"outcome":{"outcome":"cancelled"}}))
    } else {
        acpc_protocol::rpc::error(id, -32601, "Method not supported")
    };
    peer.send(reply).await
}
