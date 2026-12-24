use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use acpc_e2e::acpc_world::Completed as Capture;
use anyhow::Context;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
    routing::post,
};
use serde_json::{Value, json};

use super::NATIVE_MODEL;
use super::{LEAF_REPORT, LEAF_TASK, MIDDLE_REPORT, MIDDLE_TASK};

pub(super) fn lh_binary() -> anyhow::Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
            .canonicalize()?,
    )
}

#[derive(Default)]
struct Requests {
    stages: Vec<&'static str>,
    failures: Vec<&'static str>,
}

pub(super) struct LhProvider {
    pub(super) url: String,
    requests: Arc<Mutex<Requests>>,
    server: tokio::task::JoinHandle<()>,
}

impl LhProvider {
    pub(super) async fn start() -> anyhow::Result<Self> {
        let requests = Arc::new(Mutex::new(Requests::default()));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let router = Router::new()
            .route("/chat/completions", post(reply))
            .with_state(Arc::clone(&requests));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self {
            url,
            requests,
            server,
        })
    }

    pub(super) async fn finish(mut self, three_tier: bool, capture: &Capture) {
        self.server.abort();
        let _ = (&mut self.server).await;
        let requests = self.requests.lock().expect("lh fixture requests lock");
        assert!(
            requests.failures.is_empty(),
            "lh fixture: {:?}; acpc: {capture:?}",
            requests.failures
        );
        let stages: Vec<_> = requests
            .stages
            .iter()
            .copied()
            .filter(|stage| *stage != "review")
            .collect();
        let expected = if three_tier {
            &["delegate", "tool_result", "middle_join"][..]
        } else {
            &["worker"][..]
        };
        assert_eq!(
            stages, expected,
            "lh fixture stages: {:?}; acpc: {capture:?}",
            requests.stages
        );
    }
}

impl Drop for LhProvider {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn stream(first: Option<Value>) -> Response {
    let done = json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}});
    let mut frames: Vec<_> = first.into_iter().map(|row| row.to_string()).collect();
    frames.push(done.to_string());
    frames.push("[DONE]".into());
    Sse::new(futures_util::stream::iter(frames.into_iter().map(
        |frame| Ok::<_, std::convert::Infallible>(Event::default().data(frame)),
    )))
    .into_response()
}

fn text(value: &str) -> Response {
    stream(Some(
        json!({"choices":[{"delta":{"content":value},"finish_reason":null}]}),
    ))
}

fn decide(body: &Value) -> Result<(&'static str, Response), &'static str> {
    if body["model"] != NATIVE_MODEL {
        return Err("unexpected model");
    }
    let messages = body["messages"].as_array().ok_or("missing chat messages")?;
    let last = messages.last().ok_or("empty chat messages")?;
    let content = last["content"].to_string();
    let all = body["messages"].to_string();
    if all.contains("You are a command approval reviewer for a coding agent.") {
        return Ok(("review", Json(json!({"choices":[{"message":{"role":"assistant","content":"REVIEW\nneeds user decision"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}})).into_response()));
    }
    if body["stream"] != true {
        return Err("expected streaming chat");
    }
    if last["role"] == "tool" {
        if content.contains("delegated") && content.contains("handle") {
            return Ok(("tool_result", stream(None)));
        }
        return Err("IPC delegate did not return an assignment handle");
    }
    if content.contains("ACPC SUBAGENT UPDATE") {
        if content.contains(LEAF_REPORT) {
            return Ok(("middle_join", text(MIDDLE_REPORT)));
        }
        return Err("lh join wakeup lost the Codex leaf report");
    }
    if all.contains("You are a bounded worker") && content.contains(MIDDLE_TASK) {
        return Ok(("worker", text(LEAF_REPORT)));
    }
    if all.contains("You are a middle")
        && all.contains("acpc-worker delegate")
        && content.contains(MIDDLE_TASK)
    {
        let arguments =
            json!({"command":format!("acpc-worker delegate --label leaf --task '{LEAF_TASK}'")})
                .to_string();
        return Ok((
            "delegate",
            stream(Some(
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"fixture_lh_delegate","type":"function","function":{"name":"bash","arguments":arguments}}]},"finish_reason":"tool_calls"}]}),
            )),
        ));
    }
    Err("unrecognized lh request")
}

async fn reply(State(state): State<Arc<Mutex<Requests>>>, Json(body): Json<Value>) -> Response {
    let mut requests = state.lock().expect("lh fixture requests lock");
    match decide(&body) {
        Ok((stage, reply)) => {
            requests.stages.push(stage);
            reply
        }
        Err(error) => {
            requests.failures.push(error);
            (StatusCode::BAD_REQUEST, error).into_response()
        }
    }
}
