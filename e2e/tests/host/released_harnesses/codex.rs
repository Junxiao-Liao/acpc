use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use acpc_e2e::{
    acpc_world::{AcpcWorld, parse_jsonl, run_capture},
    mock_http::MockServer,
    seed_harness,
};
use anyhow::Context;
use serde_json::{Value, json};

#[path = "codex_orchestration.rs"]
mod orchestration;

pub(super) use super::{MODEL, NATIVE_MODEL, STATIC_PROVIDER, install_provider};
use super::{clean_command, prepare_workspace};

const RESPONSES: &str = "/v1/responses";
const TURNS: [(&str, &str); 2] = [
    ("acpc fixture first prompt", "first fixture reply"),
    ("acpc fixture resumed prompt", "second fixture reply"),
];

fn response_events(index: usize, text: &str) -> Vec<(Option<String>, String)> {
    let response = format!("resp_fixture_{index}");
    let item = format!("msg_fixture_{index}");
    events([
        json!({"type":"response.created","response":{"id":response}}),
        json!({"type":"response.output_item.added","item":{"id":item,"type":"message","role":"assistant","content":[]}}),
        json!({"type":"response.output_text.delta","delta":text,"item_id":item,"output_index":0,"content_index":0}),
        json!({"type":"response.output_item.done","item":{"id":item,"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}}),
        completed_event(&response),
    ])
}

fn events(values: impl IntoIterator<Item = Value>) -> Vec<(Option<String>, String)> {
    values
        .into_iter()
        .map(|event| (event["type"].as_str().map(str::to_owned), event.to_string()))
        .collect()
}

fn completed_event(response: &str) -> Value {
    json!({"type":"response.completed","response":{"id":response,"usage":{"input_tokens":0,"input_tokens_details":null,"output_tokens":0,"output_tokens_details":null,"total_tokens":0}}})
}

fn configure_codex(codex_home: &Path, base_url: &str) -> anyhow::Result<()> {
    fs::create_dir(codex_home)?;
    fs::write(
        codex_home.join("config.toml"),
        format!(
            r#"model = "gpt-5.4"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "read-only"
web_search = "disabled"
check_for_update_on_startup = false

[analytics]
enabled = false

[model_providers.fixture]
name = "Fixture"
base_url = "{base_url}/v1"
wire_api = "responses"
"#
        ),
    )?;
    Ok(())
}

fn register_codex(
    world: &AcpcWorld,
    name: &str,
    binary: &Path,
    home: &Path,
    codex_home: &Path,
    default: bool,
) -> anyhow::Result<()> {
    seed_harness(
        &world.data_dir,
        name,
        binary,
        &[],
        &[
            ("HOME".into(), home.display().to_string()),
            ("CODEX_HOME".into(), codex_home.display().to_string()),
        ],
        default,
    )
}

fn single_turn_native_session(first: &[Value]) -> anyhow::Result<&str> {
    let bindings: Vec<_> = first
        .iter()
        .filter(|row| row["kind"] == "harness_bound")
        .collect();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0]["harness_id"], "codex");
    let native_id = bindings[0]["native_session_id"]
        .as_str()
        .context("native Codex session ID missing")?;
    assert_eq!(
        first
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    Ok(native_id)
}

fn assert_provider_received_both_turns(provider: &MockServer) -> anyhow::Result<()> {
    let requests = provider.log.all();
    assert_eq!(requests.len(), TURNS.len());
    for (request, (prompt, _)) in requests.iter().zip(TURNS) {
        assert_eq!(request.path, RESPONSES);
        assert_eq!(request.method, "POST");
        let payload: Value = request.body_json().context("invalid Responses request")?;
        assert!(
            payload["input"].to_string().contains(prompt),
            "provider did not receive {prompt:?}"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN pointing to a local or released codex-acp executable"]
async fn codex_native_session_resumes_and_preserves_both_provider_turns() -> anyhow::Result<()> {
    let codex = PathBuf::from(std::env::var_os("ACPC_CODEX_BIN").context("set ACPC_CODEX_BIN")?)
        .canonicalize()?;
    let path: OsString = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    let codex_home = world.path("codex");
    prepare_workspace(&world, &home, &path).await?;
    let provider = MockServer::start().await?;
    configure_codex(&codex_home, &provider.url)?;
    register_codex(&world, "codex", &codex, &home, &codex_home, true)?;
    let command = || {
        let mut command = world.command();
        clean_command(&mut command, &home, &path);
        command.current_dir(&world.workspace);
        command
    };

    let (first_prompt, first_reply) = TURNS[0];
    provider.on_sse_request("POST", RESPONSES, &response_events(1, first_reply), false);
    let opened = run_capture(
        command()
            .args(["--harness", "codex", "--prompt", first_prompt, "--cwd"])
            .arg(&world.workspace),
        40,
    )
    .await;
    assert!(opened.success(), "new Codex session: {opened:?}");
    assert_eq!(opened.stdout, first_reply);
    let id = opened.session_id().context("logical session ID missing")?;
    let first = world.replay_events(&id, None).await;
    let native_id = single_turn_native_session(&first)?;
    let listed = run_capture(
        command()
            .args(["--harness", "codex", "--list-native", "--cwd"])
            .arg(&world.workspace),
        20,
    )
    .await;
    assert!(listed.success(), "list native Codex sessions: {listed:?}");
    let listing = parse_jsonl(&listed.stdout);
    assert!(
        listing.iter().any(|row| row["sessionId"] == native_id
            && row["cwd"].as_str().map(Path::new) == Some(world.workspace.as_path())),
        "native session not listed: {listing:?}"
    );

    let (second_prompt, second_reply) = TURNS[1];
    provider.on_sse_request("POST", RESPONSES, &response_events(2, second_reply), false);
    let resumed = run_capture(
        command().args(["--resume", &id, "--prompt", second_prompt]),
        40,
    )
    .await;
    assert!(resumed.success(), "resume Codex session: {resumed:?}");
    assert_eq!(resumed.stdout, second_reply);
    assert_eq!(resumed.session_id().as_deref(), Some(id.as_str()));
    let replayed = world.replay_events(&id, None).await;
    assert!(
        replayed.starts_with(&first),
        "Codex resume rewrote prior replay"
    );
    assert_eq!(
        replayed
            .iter()
            .filter(|row| row["kind"] == "harness_bound")
            .count(),
        1
    );
    assert_eq!(
        replayed
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        2
    );
    let chunks: String = replayed
        .iter()
        .filter(|row| {
            row["kind"] == "agent_update" && row["update"]["sessionUpdate"] == "agent_message_chunk"
        })
        .filter_map(|row| row["update"]["content"]["text"].as_str())
        .collect();
    assert_eq!(chunks, format!("{first_reply}{second_reply}"));
    assert_provider_received_both_turns(&provider)?;
    provider.shutdown().await;
    Ok(())
}
