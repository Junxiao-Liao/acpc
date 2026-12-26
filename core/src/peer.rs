use std::time::Duration;

use acpc_protocol::rpc::{self, RpcError, RpcMessage};
use anyhow::anyhow;
use rust_i18n::t;
use serde_json::Value;
use tokio::time::{Instant, timeout, timeout_at};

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
const UNUSABLE_MESSAGE: i64 = -32603;
const LONGEST_SILENCE_AT_THE_START: Duration = Duration::from_secs(300);
const LONGEST_SILENCE_OF_A_CONTROL: Duration = Duration::from_secs(30);
const MOST_BYTES_OF_A_REQUEST: usize = 8 * MEGABYTE;
const MEGABYTE: usize = 1024 * 1024;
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
        match self.answer_to(method, params, update).await {
            Ok(answer) => Ok(answer),
            Err(error) => {
                tokio::time::sleep(TIME_FOR_STDERR_TO_ARRIVE).await;
                Err(self.enrich(error))
            }
        }
    }

    async fn answer_to(
        &mut self,
        method: &str,
        params: Value,
        mut update: impl FnMut(&str, &Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<Value> {
        let silence = longest_silence(method);
        let expected_id = timeout(silence, self.start_request(method, params))
            .await
            .map_err(|_| no_answer_for(silence))??;
        let mut last_sign_of_life = Instant::now();
        loop {
            let Ok(line) = timeout_at(last_sign_of_life + silence, self.next_line()).await else {
                last_sign_of_life = self
                    .io
                    .stderr
                    .last_line_at()
                    .filter(|written_at| *written_at > last_sign_of_life)
                    .ok_or_else(|| no_answer_for(silence))?;
                continue;
            };
            let message = match line? {
                Some(Received::Rpc(message)) => message,
                Some(Received::Notice(notice)) => {
                    self.untold.push_back(notice);
                    continue;
                }
                None => continue,
            };
            last_sign_of_life = Instant::now();
            match message {
                RpcMessage::Response { id, outcome } if id == expected_id => {
                    return outcome.map_err(|error| refused_call(method, &error));
                }
                RpcMessage::Response { .. } => {}
                RpcMessage::Notification { method, params } => update(&method, &params)?,
                RpcMessage::Request { id, method, .. } => {
                    reject_agent_request(self, id, &method).await?;
                }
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
fn longest_silence(method: &str) -> Duration {
    match method {
        "initialize" | "session/new" | "session/load" | "session/resume" => {
            LONGEST_SILENCE_AT_THE_START
        }
        _ => LONGEST_SILENCE_OF_A_CONTROL,
    }
}

fn no_answer_for(silence: Duration) -> anyhow::Error {
    DriverError::turn_timeout(t!(REQUEST_TIMED_OUT, seconds = silence.as_secs()))
}

fn failed_answer(id: Value, message: String) -> Received {
    Received::Rpc(RpcMessage::Response {
        id,
        outcome: Err(RpcError {
            code: UNUSABLE_MESSAGE,
            message,
            data: None,
        }),
    })
}

fn log_skipped_line(start: &str, problem: &str) {
    log_error(
        "acp",
        "skipped_line",
        "a line of the harness was skipped",
        &LogFields::new().details(serde_json::json!({"start": start, "problem": problem})),
    );
}

fn refused_call(method: &str, error: &RpcError) -> anyhow::Error {
    let rendered = format_rpc_error(error);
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
    if asks_for_login(error) {
        DriverError::login_required(rendered)
    } else {
        DriverError::transient(rendered)
    }
}

