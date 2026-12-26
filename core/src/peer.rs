use std::time::Duration;

use acpc_protocol::rpc::{self, RpcError, RpcMessage};
use anyhow::anyhow;
use rust_i18n::t;
use serde_json::Value;
use tokio::time::timeout;

use crate::diagnostics::{
    LogFields, StderrCapture, WireTracer, log_error, redact_json_value, redact_secrets,
};
use crate::driver_error::{DriverError, enrich_driver_error};
use crate::native_delegation::NativeDelegation;
use crate::strings::peer::{
    CONNECTION_CLOSED, ERROR_WITH_STDERR_TAIL, REQUEST_ID_OVERFLOW, REQUEST_TIMED_OUT, RPC_ERROR,
    RPC_ERROR_DATA, UNSERIALIZABLE_DATA,
};
use crate::transport::WireTransport;

const AUTHENTICATION_REQUIRED: i64 = -32000;
const LONGEST_WAIT_FOR_AN_ANSWER: Duration = Duration::from_secs(30);
const TIME_FOR_STDERR_TO_ARRIVE: Duration = Duration::from_millis(50);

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

    pub(crate) fn native_delegation(&self) -> &NativeDelegation {
        &self.io.native_delegation
    }

    pub fn stderr(&self) -> &StderrCapture {
        &self.io.stderr
    }

    pub fn bind_trace_session(&self, session_id: &str) {
        if let Some(trace) = self.trace.as_ref() {
            trace.bind_session(session_id);
        }
    }

    pub(crate) fn enrich(&self, error: anyhow::Error) -> anyhow::Error {
        let rendered = format!("{error:#}");
        let tail = self
            .io
            .stderr
            .tail(crate::diagnostics::REPORT_TAIL_LINES)
            .lines()
            .filter(|line| !rendered.contains(line.trim_matches(['[', ']', ' '])))
            .collect::<Vec<_>>()
            .join("\n");
        if tail.is_empty() {
            return error;
        }
        let enriched = t!(ERROR_WITH_STDERR_TAIL, error = rendered, tail = tail).to_string();
        enrich_driver_error(&error, enriched.clone()).unwrap_or_else(|| anyhow!(enriched))
    }

    pub async fn start_request(&mut self, method: &str, params: Value) -> anyhow::Result<u64> {
        let id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| DriverError::protocol_violation(t!(REQUEST_ID_OVERFLOW).to_string()))?;
        let message = rpc::request(id, method, &params);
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
                rpc::parse(&value).map_err(DriverError::protocol_violation)
            }
            Some(Err(error)) => Err(self.enrich(error)),
            None => Err(self.enrich(DriverError::harness_disconnected(
                t!(CONNECTION_CLOSED).to_string(),
            ))),
        }
    }

    pub async fn send(&self, message: Value) -> anyhow::Result<()> {
        if let Some(trace) = self.trace.as_ref() {
            trace.log_frame("out", &message);
        }
        self.io.outgoing.send(message).await.map_err(|_| {
            self.enrich(DriverError::harness_disconnected(
                t!(CONNECTION_CLOSED).to_string(),
            ))
        })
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
        let result = timeout(LONGEST_WAIT_FOR_AN_ANSWER, async {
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
                                &LogFields::new().details(serde_json::json!({
                                    "method": method,
                                    "code": error.code,
                                    "data": error.data,
                                })),
                            );
                            if asks_for_login(&error) {
                                DriverError::login_required(rendered)
                            } else {
                                DriverError::transient(rendered)
                            }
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
            Ok(Ok(result)) => Ok(result),
            Ok(Err(error)) => {
                tokio::time::sleep(TIME_FOR_STDERR_TO_ARRIVE).await;
                Err(self.enrich(error))
            }
            Err(_) => {
                let seconds = LONGEST_WAIT_FOR_AN_ANSWER.as_secs();
                let reason = t!(REQUEST_TIMED_OUT, seconds = seconds).to_string();
                Err(self.enrich(DriverError::turn_timeout(reason)))
            }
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

fn asks_for_login(error: &RpcError) -> bool {
    let message = error.message.to_ascii_lowercase();
    error.code == AUTHENTICATION_REQUIRED
        && ["auth", "login", "log in", "sign in"]
            .iter()
            .any(|word| message.contains(word))
}

pub fn format_rpc_error(error: &RpcError) -> String {
    let message = redact_secrets(&error.message);
    let base = t!(RPC_ERROR, code = error.code, message = message.as_str()).to_string();
    let Some(data) = error.data.as_ref().filter(|data| !data.is_null()) else {
        return base;
    };
    let rendered = serde_json::to_string(&redact_json_value(data))
        .unwrap_or_else(|_| t!(UNSERIALIZABLE_DATA).to_string());
    let bounded: String = rendered.chars().take(400).collect();
    let suffix = if rendered.chars().count() > 400 {
        "…"
    } else {
        ""
    };
    t!(
        RPC_ERROR_DATA,
        base = base,
        bounded = bounded,
        suffix = suffix
    )
    .to_string()
}

pub async fn reject_agent_request(peer: &Peer, id: Value, method: &str) -> anyhow::Result<()> {
    let reply = if method == "session/request_permission" {
        acpc_protocol::rpc::result(&id, &serde_json::json!({"outcome":{"outcome":"cancelled"}}))
    } else {
        acpc_protocol::rpc::error(&id, -32601, "Method not supported")
    };
    peer.send(reply).await
}
