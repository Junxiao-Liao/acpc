use std::collections::VecDeque;
use std::time::Duration;

use acpc_protocol::orchestration::FailureKind;
use acpc_protocol::rpc::{self, RpcError, RpcMessage};
use acpc_protocol::tool_call::with_readable_arguments;
use rust_i18n::t;
use serde_json::Value;
use tokio::time::{Instant, timeout, timeout_at};

use crate::diagnostics::{
    LogFields, StderrCapture, WireTracer, log_error, redact_json_value, redact_secrets,
};
use crate::failure::{Failure, failure_in_answer, failure_of, harness_must_start_again};
use crate::native_delegation::NativeDelegation;
use crate::strings::peer::{
    CONNECTION_CLOSED, ERROR_WITH_STDERR_TAIL, LINE_WITHOUT_MESSAGE, MESSAGE_TOO_LARGE,
    REQUEST_ID_OVERFLOW, REQUEST_TIMED_OUT, REQUEST_TOO_LARGE, RPC_ERROR, RPC_ERROR_CODE,
    RPC_ERROR_DATA, UNSERIALIZABLE_DATA,
};
use crate::transport::{IncomingLine, LargeMessage, WireTransport, start_of};

const UNUSABLE_MESSAGE: i64 = -32603;
const LONGEST_SILENCE_AT_THE_START: Duration = Duration::from_secs(300);
const LONGEST_SILENCE_OF_A_CONTROL: Duration = Duration::from_secs(30);
const MOST_BYTES_OF_A_REQUEST: usize = 8 * MEGABYTE;
const MEGABYTE: usize = 1024 * 1024;
const TIME_FOR_STDERR_TO_ARRIVE: Duration = Duration::from_millis(50);
const TIME_FOR_THE_REASON_TO_ARRIVE: Duration = Duration::from_secs(1);

pub struct Peer {
    io: WireTransport,
    next_id: u64,
    trace: Option<WireTracer>,
    untold: VecDeque<String>,
    told_of_an_odd_line: bool,
    pub(crate) log_fields: Box<LogFields>,
}

pub enum Received {
    Rpc(RpcMessage),
    Notice(String),
}

impl Peer {
    pub fn new(io: WireTransport) -> Self {
        Self {
            io,
            next_id: 0,
            trace: WireTracer::new(),
            untold: VecDeque::new(),
            told_of_an_odd_line: false,
            log_fields: Box::default(),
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
        Failure {
            detail: enriched,
            ..failure_of(&error)
        }
        .into()
    }

    pub async fn start_request(&mut self, method: &str, params: Value) -> anyhow::Result<u64> {
        let id = self.next_id.checked_add(1).ok_or_else(|| {
            Failure::error(
                FailureKind::HarnessLost,
                t!(REQUEST_ID_OVERFLOW).to_string(),
            )
        })?;
        let message = rpc::request(id, method, &params);
        if let Err(closed) = self.send(message).await {
            return Err(self.reason_for_closing(closed).await);
        }
        self.next_id = id;
        Ok(id)
    }

    async fn reason_for_closing(&mut self, closed: anyhow::Error) -> anyhow::Error {
        if !harness_must_start_again(&closed) {
            return closed;
        }
        let reason = async {
            loop {
                if let Err(reason) = self.next_line().await {
                    return reason;
                }
            }
        };
        timeout(TIME_FOR_THE_REASON_TO_ARRIVE, reason)
            .await
            .unwrap_or(closed)
    }

    pub async fn receive(&mut self) -> anyhow::Result<Received> {
        if let Some(notice) = self.untold.pop_front() {
            return Ok(Received::Notice(notice));
        }
        loop {
            if let Some(received) = self.next_line().await? {
                return Ok(received);
            }
        }
    }

    async fn next_line(&mut self) -> anyhow::Result<Option<Received>> {
        match self.io.incoming.recv().await {
            Some(Ok(IncomingLine::Message(value))) => {
                let value = with_readable_arguments(value);
                if let Some(trace) = self.trace.as_ref() {
                    trace.log_frame("in", &value);
                }
                Ok(rpc::parse(&value).map_or_else(
                    |problem| self.unusable(&value, problem),
                    |message| Some(Received::Rpc(message)),
                ))
            }
            Some(Ok(IncomingLine::NoMessage { start })) => {
                Ok(self.skip(&start, "no JSON").map(Received::Notice))
            }
            Some(Ok(IncomingLine::TooLarge { request })) => Ok(Some(self.too_large(request))),
            Some(Err(error)) => Err(self.enrich(error)),
            None => Err(self.enrich(Failure::error(
                FailureKind::HarnessLost,
                t!(CONNECTION_CLOSED).to_string(),
            ))),
        }
    }

    fn log_skipped_line(&self, start: &str, problem: &str) {
        log_error(
            "acp",
            "skipped_line",
            "a line of the harness was skipped",
            &LogFields::clone(&self.log_fields)
                .details(serde_json::json!({"problem": problem}))
                .contents(serde_json::json!({"start": start})),
        );
    }

    fn refused_call(&self, method: &str, error: &RpcError) -> anyhow::Error {
        let rendered = format_rpc_error(error);
        log_error(
            "acp",
            "rpc_error",
            t!(RPC_ERROR_CODE, code = error.code),
            &LogFields::clone(&self.log_fields)
                .details(serde_json::json!({"method": method, "code": error.code}))
                .contents(serde_json::json!({"error": rendered})),
        );
        failure_in_answer(error, rendered).into()
    }

    fn unusable(&mut self, value: &Value, problem: &str) -> Option<Received> {
        let answered = value
            .get("id")
            .filter(|id| !id.is_null() && value.get("method").is_none());
        let start = start_of(&redact_json_value(value).to_string());
        match answered {
            Some(id) => {
                self.log_skipped_line(&start, problem);
                Some(failed_answer(id.clone(), problem.to_owned()))
            }
            None => self.skip(&start, problem).map(Received::Notice),
        }
    }

    fn skip(&mut self, start: &str, problem: &str) -> Option<String> {
        self.log_skipped_line(start, problem);
        let is_first = !std::mem::replace(&mut self.told_of_an_odd_line, true);
        is_first.then(|| t!(LINE_WITHOUT_MESSAGE, start = redact_secrets(start)).into_owned())
    }

    fn too_large(&self, message: Option<LargeMessage>) -> Received {
        let notice = t!(MESSAGE_TOO_LARGE).into_owned();
        self.log_skipped_line("", &notice);
        match message {
            Some(LargeMessage { id, asks: false }) => failed_answer(id, notice),
            Some(LargeMessage { id, asks: true }) => {
                let refusal = rpc::error(&id, UNUSABLE_MESSAGE, "Message too large").to_string();
                let _ = self.io.outgoing.try_send(refusal);
                Received::Notice(notice)
            }
            None => Received::Notice(notice),
        }
    }

    pub async fn send(&self, message: Value) -> anyhow::Result<()> {
        if let Some(trace) = self.trace.as_ref() {
            trace.log_frame("out", &message);
        }
        let line = message.to_string();
        if line.len() > MOST_BYTES_OF_A_REQUEST {
            return Err(Failure::error(
                FailureKind::Failed,
                t!(
                    REQUEST_TOO_LARGE,
                    size = line.len().div_ceil(MEGABYTE),
                    most = MOST_BYTES_OF_A_REQUEST / MEGABYTE
                ),
            ));
        }
        self.io.outgoing.send(line).await.map_err(|_| {
            self.enrich(Failure::error(
                FailureKind::HarnessLost,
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
        update: impl FnMut(&str, &Value) -> anyhow::Result<()>,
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
                    return outcome.map_err(|error| self.refused_call(method, &error));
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

fn longest_silence(method: &str) -> Duration {
    match method {
        "initialize" | "session/new" | "session/load" | "session/resume" => {
            LONGEST_SILENCE_AT_THE_START
        }
        _ => LONGEST_SILENCE_OF_A_CONTROL,
    }
}

fn no_answer_for(silence: Duration) -> anyhow::Error {
    Failure::error(
        FailureKind::TimedOut,
        t!(REQUEST_TIMED_OUT, seconds = silence.as_secs()),
    )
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

const ERROR_DATA_CHARACTERS: usize = 8_000;

pub fn format_rpc_error(error: &RpcError) -> String {
    let message = redact_secrets(&error.message);
    let base = t!(RPC_ERROR, code = error.code, message = message.as_str()).to_string();
    let Some(data) = error.data.as_ref().filter(|data| !data.is_null()) else {
        return base;
    };
    let rendered = serde_json::to_string(&redact_json_value(data))
        .unwrap_or_else(|_| t!(UNSERIALIZABLE_DATA).to_string());
    let shown = rendered
        .char_indices()
        .nth(ERROR_DATA_CHARACTERS)
        .map_or(rendered.as_str(), |(end, _)| &rendered[..end]);
    let suffix = if shown.len() < rendered.len() {
        "…"
    } else {
        ""
    };
    t!(
        RPC_ERROR_DATA,
        base = base,
        bounded = shown,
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
