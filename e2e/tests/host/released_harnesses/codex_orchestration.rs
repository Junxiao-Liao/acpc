#[path = "mixed.rs"]
mod mixed;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
use anyhow::Context;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::sse::{Event as SseEvent, Sse},
    routing::post,
};
use serde_json::{Value, json};

use super::{
    MODEL, NATIVE_MODEL, STATIC_PROVIDER, clean_command, install_provider, prepare_workspace,
    seed_harness,
};
use super::{RESPONSES, completed_event, configure_codex, events, register_codex, response_events};

const ROOT_TASK: &str = "fixture root coordination task";
const MIDDLE_TASK: &str = "fixture bounded coordination task";
const LEAF_TASK: &str = "fixture nested worker task";
const LEAF_REPORT: &str = "fixture leaf report";
const MIDDLE_REPORT: &str = "fixture middle report";
const FINAL: &str = "fixture Codex lead final";

type Frame = (Option<String>, String);

fn delegate_frames(index: usize, label: &str, task: &str) -> Vec<Frame> {
    let response = format!("resp_fixture_{index}");
    let arguments = json!({"tasks":[{"label":label,"task":task}]}).to_string();
    events([
        json!({"type":"response.created","response":{"id":response}}),
        json!({"type":"response.output_item.done","item":{"type":"function_call","call_id":format!("call_fixture_{index}"),"namespace":"mcp__acpc_subagents","name":"delegate","arguments":arguments}}),
        completed_event(&response),
    ])
}

fn idle_frames(index: usize) -> Vec<Frame> {
    let response = format!("resp_fixture_{index}");
    events([
        json!({"type":"response.created","response":{"id":response}}),
        completed_event(&response),
    ])
}

fn decide(body: &Value, index: usize, three_tier: bool) -> Result<Vec<Frame>, &'static str> {
    let input = body["input"].as_array().ok_or("missing Responses input")?;
    let last = input.last().ok_or("empty Responses input")?;
    let last_text = last.to_string();
    if last["type"] == "function_call_output" {
        return if last_text.contains("delegated") && last_text.contains("handle") {
            Ok(idle_frames(index))
        } else {
            Err("delegate did not return an assignment handle")
        };
    }
    let lead = body.to_string().contains("You are the lead");
    if last_text.contains("ACPC SUBAGENT UPDATE") {
        if !lead && three_tier && last_text.contains(LEAF_REPORT) {
            return Ok(response_events(index, MIDDLE_REPORT));
        }
        if lead
            && last_text.contains(if three_tier {
                MIDDLE_REPORT
            } else {
                LEAF_REPORT
            })
        {
            return Ok(response_events(index, FINAL));
        }
        return Err("join wakeup lost the expected worker report");
    }
    if lead && last_text.contains(ROOT_TASK) {
        return Ok(delegate_frames(index, "coordinator", MIDDLE_TASK));
    }
    if three_tier && last_text.contains(MIDDLE_TASK) && last_text.contains("You are a middle") {
        return Ok(delegate_frames(index, "leaf", LEAF_TASK));
    }
    if last_text.contains("You are a bounded worker")
        && last_text.contains(if three_tier { LEAF_TASK } else { MIDDLE_TASK })
    {
        return Ok(response_events(index, LEAF_REPORT));
    }
    Err("unrecognized Codex fixture request")
}

struct Provider {
    three_tier: bool,
    index: AtomicUsize,
    failures: std::sync::Mutex<Vec<&'static str>>,
}

async fn respond(
    State(provider): State<Arc<Provider>>,
    Json(body): Json<Value>,
) -> Result<
    Sse<impl futures_util::Stream<Item = Result<SseEvent, std::convert::Infallible>>>,
    (StatusCode, &'static str),
> {
    let index = provider.index.fetch_add(1, Ordering::Relaxed);
    let frames = decide(&body, index, provider.three_tier).map_err(|error| {
        provider
            .failures
            .lock()
            .expect("provider failures lock")
            .push(error);
        (StatusCode::BAD_REQUEST, error)
    })?;
    let frames: Vec<_> = frames
        .into_iter()
        .map(|(kind, data)| {
            let event = SseEvent::default().data(data);
            Ok(match kind {
                Some(kind) => event.event(kind),
                None => event,
            })
        })
        .collect();
    Ok(Sse::new(futures_util::stream::iter(frames)))
}

fn verify(replay: &[Value], three_tier: bool, mixed: bool) -> anyhow::Result<()> {
    let binding: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "harness_bound")
        .collect();
    assert_eq!(binding.len(), 1);
    assert_eq!(binding[0]["harness_id"], "lead");
    let root = binding[0]["logical_session_id"]
        .as_str()
        .context("root logical ID")?;
    assert_ne!(binding[0]["native_session_id"], root);
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    let projections: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "orchestration_update")
        .collect();
    let running: Vec<_> = projections
        .iter()
        .filter(|row| {
            row["update"]["sessionUpdate"] == "subagent_update"
                && row["update"]["state"]["state"] == "running"
        })
        .collect();
    let titles: Vec<_> = running
        .iter()
        .map(|row| row["update"]["title"].as_str().unwrap_or_default())
        .collect();
    let expected = if three_tier {
        &["coordinator", "leaf"][..]
    } else {
        &["coordinator"][..]
    };
    assert_eq!(titles, expected);
    let harnesses: Vec<_> = running
        .iter()
        .map(|row| row["update"]["harness_id"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        harnesses,
        match (three_tier, mixed) {
            (false, false) => &["worker"][..],
            (true, false) => &["middle", "worker"][..],
            (false, true) => &["lh"][..],
            (true, true) => &["lh", "worker"][..],
        }
    );
    let coordinator = running[0]["update"]["sessionId"]
        .as_str()
        .context("coordinator ID")?;
    assert_eq!(running[0]["session_id"], root);
    assert_ne!(coordinator, root);
    let mut edges = vec![(root, coordinator, MIDDLE_TASK)];
    if three_tier {
        let leaf = running[1]["update"]["sessionId"]
            .as_str()
            .context("leaf ID")?;
        assert_eq!(running[1]["session_id"], coordinator);
        assert_ne!(leaf, root);
        assert_ne!(leaf, coordinator);
        edges.extend([
            (coordinator, leaf, LEAF_TASK),
            (leaf, coordinator, LEAF_REPORT),
            (coordinator, root, MIDDLE_REPORT),
        ]);
    } else {
        edges.push((coordinator, root, LEAF_REPORT));
    }
    let actual: Vec<_> = projections
        .iter()
        .map(|row| &row["update"])
        .filter(|update| update["sessionUpdate"] == "session_message")
        .map(|update| {
            (
                update["senderSessionId"].as_str().unwrap_or_default(),
                update["recipientSessionId"].as_str().unwrap_or_default(),
                update["content"][0]["text"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(actual, edges);
    for title in expected {
        assert!(
            projections
                .iter()
                .any(|row| row["update"]["title"] == *title
                    && row["update"]["sessionUpdate"] == "subagent_update"
                    && row["update"]["state"]["stopReason"] == "completed"),
            "missing completed projection for {title}"
        );
    }
    Ok(())
}

async fn run_case(three_tier: bool, mixed_lh: Option<&std::path::Path>) -> anyhow::Result<()> {
    let codex = PathBuf::from(std::env::var_os("ACPC_CODEX_BIN").context("set ACPC_CODEX_BIN")?)
        .canonicalize()?;
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    let codex_home = world.path("codex");
    prepare_workspace(&world, &home, &path).await?;
    let provider = Arc::new(Provider {
        three_tier,
        index: AtomicUsize::new(0),
        failures: std::sync::Mutex::new(Vec::new()),
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("http://{}", listener.local_addr()?);
    let router = Router::new()
        .route(RESPONSES, post(respond))
        .with_state(Arc::clone(&provider));
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    configure_codex(&codex_home, &url)?;
    for name in ["lead", "middle", "worker"] {
        register_codex(&world, name, &codex, &home, &codex_home, name == "lead")?;
    }
    let lh_provider = if let Some(lh) = mixed_lh {
        let provider = mixed::LhProvider::start().await?;
        install_provider(lh, &world, &home, &path, &provider.url, STATIC_PROVIDER).await?;
        seed_harness(
            &world.data_dir,
            "lh",
            lh,
            &["acp".into()],
            &[("HOME".into(), home.display().to_string())],
            false,
        )?;
        Some(provider)
    } else {
        None
    };
    let mut command = world.command();
    clean_command(&mut command, &home, &path);
    command
        .current_dir(&world.workspace)
        .args([
            "--harness",
            "lead",
            "--worker",
            if mixed_lh.is_some() && !three_tier {
                "lh"
            } else {
                "worker"
            },
            "--allow-automated-workers",
            "--prompt",
            ROOT_TASK,
            "--cwd",
        ])
        .arg(&world.workspace);
    if three_tier {
        command.args(["--middle", if mixed_lh.is_some() { "lh" } else { "middle" }]);
    }
    if mixed_lh.is_some() {
        if three_tier {
            command.args([
                "--middle-model",
                MODEL,
                "--allow-exec",
                "acpc-worker:delegate",
            ]);
        } else {
            command.args(["--worker-model", MODEL]);
        }
    }
    let result = run_capture(&mut command, 60).await;
    server.abort();
    let _ = server.await;
    if let Some(provider) = lh_provider {
        provider.finish(three_tier, &result).await;
    }
    {
        let failures = provider.failures.lock().expect("provider failures lock");
        assert!(
            failures.is_empty(),
            "Responses fixture: {failures:?}; acpc: {result:?}"
        );
    }
    assert!(result.success(), "Codex delegation failed: {result:?}");
    assert_eq!(result.stdout, FINAL);
    let id = result.session_id().context("logical session ID missing")?;
    verify(
        &world.replay_events(&id, None).await,
        three_tier,
        mixed_lh.is_some(),
    )
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN pointing to a local or released codex-acp executable"]
async fn codex_native_delegate_two_tiers() -> anyhow::Result<()> {
    run_case(false, None).await
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN pointing to a local or released codex-acp executable"]
async fn codex_native_delegate_three_tiers() -> anyhow::Result<()> {
    run_case(true, None).await
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN and ACPC_LH_BIN pointing to installed harnesses"]
async fn mixed_codex_and_lh_delegate_two_tiers() -> anyhow::Result<()> {
    run_case(false, Some(&mixed::lh_binary()?)).await
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN and ACPC_LH_BIN pointing to installed harnesses"]
async fn mixed_codex_and_lh_delegate_three_tiers() -> anyhow::Result<()> {
    run_case(true, Some(&mixed::lh_binary()?)).await
}
