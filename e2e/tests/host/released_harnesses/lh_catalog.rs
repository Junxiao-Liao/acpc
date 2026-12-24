use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use acpc_core::LocalEventStore;
use acpc_e2e::{
    acpc_world::{AcpcWorld, run_capture},
    mock_http::MockServer,
    process::CliSession,
};
use acpc_protocol::events::Event;
use anyhow::Context;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{ChildStdin, ChildStdout, Command},
    time::timeout,
};

use super::{ProviderFixture, clean_command, install_provider, prepare_workspace};

const ALPHA: &str = "alpha/fixture-reasoner";
const BETA: &str = "beta/gpt-5-fixture";
const FAST: &str = "alpha/fixture-fast";
const MODELS: [&str; 6] = [
    "alpha/fixture-static",
    FAST,
    ALPHA,
    "beta/beta-static",
    "beta/beta-vision",
    BETA,
];
const LEVELS: [&str; 4] = ["off", "low", "medium", "high"];
const BETA_LEVELS: [&str; 5] = ["off", "low", "medium", "high", "xhigh"];

fn configure_mock(server: &MockServer) {
    server.on_json("GET", "/alpha/models", 200, json!({"data":[
        {"id":"fixture-fast","name":"Fixture Fast","context_length":32768,"supported_parameters":[]},
        {"id":"fixture-reasoner","name":"Fixture Reasoner","context_length":128000,"supported_parameters":["reasoning"]}
    ]}));
    server.on_json("GET", "/beta/models", 200, json!({"data":[
        {"id":"beta-vision","name":"Beta Vision","context_length":65536,"supported_parameters":[]},
        {"id":"gpt-5-fixture","name":"Beta GPT-5","context_length":256000,"supported_parameters":["reasoning_effort"]}
    ]}));
    for (path, answer) in [
        ("/alpha/chat/completions", "fixture alpha reply"),
        ("/beta/chat/completions", "fixture beta reply"),
    ] {
        server.on_sse_request("POST", path, &[
            (None, json!({"choices":[{"delta":{"content":answer},"finish_reason":null}]}).to_string()),
            (None, json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}}).to_string()),
            (None, "[DONE]".into()),
        ], false);
    }
}

struct Wire {
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    id: u64,
    updates: Vec<Value>,
}

impl Wire {
    async fn read(&mut self) -> anyhow::Result<Value> {
        let line = self
            .output
            .next_line()
            .await?
            .context("lh closed stdout before the ACP reply")?;
        Ok(serde_json::from_str(&line)?)
    }

    async fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.id += 1;
        let id = self.id;
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.input
            .write_all(format!("{request}\n").as_bytes())
            .await?;
        self.input.flush().await?;
        timeout(Duration::from_secs(10), async {
            loop {
                let row = self.read().await?;
                if row["id"] == id && row.get("method").is_none() {
                    anyhow::ensure!(row["result"].is_object(), "{method} rejected: {row:?}");
                    return Ok(row["result"].clone());
                }
                self.updates.push(row);
            }
        })
        .await
        .with_context(|| format!("lh did not reply to {method}"))?
    }

    async fn catalog(&mut self, session_id: &str, created: Value) -> anyhow::Result<Value> {
        if has_models(&created) {
            return Ok(created);
        }
        timeout(Duration::from_secs(10), async {
            let previous = std::mem::take(&mut self.updates);
            for row in previous {
                if let Some(options) = catalog_update(&row, session_id) {
                    return Ok(options.clone());
                }
            }
            loop {
                let row = self.read().await?;
                if let Some(options) = catalog_update(&row, session_id) {
                    return Ok(options.clone());
                }
            }
        })
        .await
        .context("lh did not advertise the refreshed catalog")?
    }
}

fn config<'a>(result: &'a Value, id: &str) -> Option<&'a Value> {
    result["configOptions"].as_array()?.iter().find(|option| {
        option
            .get("configId")
            .or_else(|| option.get("id"))
            .and_then(Value::as_str)
            == Some(id)
    })
}

fn values(option: &Value) -> Vec<&str> {
    let Some(entries) = option["options"].as_array() else {
        return Vec::new();
    };
    let mut choices = Vec::new();
    for entry in entries {
        if let Some(value) = entry["value"].as_str() {
            choices.push(value);
        }
        choices.extend(values(entry));
    }
    choices
}

fn has_models(result: &Value) -> bool {
    let Some(option) = config(result, "model") else {
        return false;
    };
    let choices = values(option);
    MODELS.iter().all(|model| choices.contains(model))
}

fn catalog_update<'a>(row: &'a Value, session_id: &str) -> Option<&'a Value> {
    let params = &row["params"];
    let update = &params["update"];
    (row["method"] == "session/update"
        && params["sessionId"] == session_id
        && update["sessionUpdate"] == "config_option_update"
        && has_models(update))
    .then_some(update)
}

async fn probe_catalog(lh: &Path, cwd: &Path, home: &Path, path: &OsString) -> anyhow::Result<()> {
    let mut command = Command::new(lh);
    clean_command(&mut command, home, path);
    let mut child = command
        .arg("acp")
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut wire = Wire {
        input: child.stdin.take().context("lh stdin")?,
        output: BufReader::new(child.stdout.take().context("lh stdout")?).lines(),
        id: 0,
        updates: Vec::new(),
    };
    let initialized = wire
        .call(
            "initialize",
            json!({"protocolVersion":2,"info":{"name":"acpc-e2e","version":"0"},"capabilities":{},"clientCapabilities":{}}),
        )
        .await?;
    assert_eq!(initialized["protocolVersion"], 2);
    let created = wire
        .call("session/new", json!({"cwd":cwd,"mcpServers":[]}))
        .await?;
    let id = created["sessionId"]
        .as_str()
        .context("native session ID")?
        .to_owned();
    let catalog = wire.catalog(&id, created).await?;
    let models = values(config(&catalog, "model").context("model option")?);
    for model in MODELS {
        assert_eq!(
            models
                .iter()
                .filter(|&&candidate| candidate == model)
                .count(),
            1,
            "missing or duplicate model {model}: {models:?}"
        );
    }
    for (model, expected) in [
        (ALPHA, Some(LEVELS.as_slice())),
        (BETA, Some(BETA_LEVELS.as_slice())),
        (FAST, None),
        (ALPHA, Some(LEVELS.as_slice())),
    ] {
        let changed = wire
            .call(
                "session/set_config_option",
                json!({"sessionId":id,"configId":"model","type":"id","value":model}),
            )
            .await?;
        assert_eq!(
            config(&changed, "model").context("model option missing after switch")?["currentValue"],
            model
        );
        assert_eq!(
            config(&changed, "thought_level").map(values).as_deref(),
            expected,
            "wrong effort choices for {model}: {changed:?}"
        );
    }
    drop(wire.input);
    let (status, _) = timeout(Duration::from_secs(5), async {
        tokio::try_join!(child.wait(), async {
            while wire.output.next_line().await?.is_some() {}
            Ok(())
        })
    })
    .await??;
    assert!(status.success(), "lh ACP did not close cleanly: {status}");
    Ok(())
}

async fn wait_turn_finished(store: &LocalEventStore, id: uuid::Uuid) -> anyhow::Result<()> {
    let mut subscription = store.subscribe(id, 0).await?;
    timeout(Duration::from_secs(10), async {
        loop {
            if subscription
                .next_batch()
                .await?
                .iter()
                .any(|row| matches!(row.event, Event::PromptFinished { .. }))
            {
                return Ok::<(), anyhow::Error>(());
            }
        }
    })
    .await
    .context("acpc did not commit the completed turn")??;
    Ok(())
}

fn assert_provider_saw_selected_efforts(server: &MockServer) -> anyhow::Result<()> {
    let requests = server.log.all();
    let completions: Vec<_> = requests
        .iter()
        .filter(|request| request.method == "POST")
        .collect();
    assert_eq!(completions.len(), 3);
    for (request, (route, model, effort)) in completions.into_iter().zip([
        ("/beta/chat/completions", "gpt-5-fixture", "high"),
        ("/alpha/chat/completions", "fixture-reasoner", "low"),
        ("/alpha/chat/completions", "fixture-reasoner", "low"),
    ]) {
        let payload = request.body_json().context("provider request JSON")?;
        assert_eq!(request.path, route);
        assert_eq!(payload["model"], model);
        assert_eq!(payload["reasoning_effort"], effort);
    }
    assert!(
        requests
            .iter()
            .filter(|request| request.method != "POST")
            .all(|request| request.method == "GET"
                && matches!(request.path.as_str(), "/alpha/models" | "/beta/models")),
        "unexpected non-completion provider request"
    );
    for route in ["/alpha/models", "/beta/models"] {
        assert!(
            !server.log.matching("GET", route).is_empty(),
            "provider catalog never fetched: {route}"
        );
    }
    Ok(())
}

async fn drive_model_and_effort_switches(
    session: &mut CliSession,
    store: &LocalEventStore,
    id: uuid::Uuid,
) -> anyhow::Result<()> {
    session.send_line("/model").await?;
    for model in MODELS {
        session.wait_stderr(model, 1, 10).await?;
    }
    assert!(
        session.stderr_so_far().contains(&format!("* {ALPHA}  ")),
        "configured default model not selected"
    );
    session.send_line("/effort low").await?;
    session.wait_stderr("Effort: low", 1, 10).await?;
    session.send_line(&format!("/model {BETA}")).await?;
    session
        .wait_stderr(&format!("Model: {BETA}"), 1, 10)
        .await?;
    session.send_line("/effort high").await?;
    session.wait_stderr("Effort: high", 1, 10).await?;
    session.send_line("ping beta").await?;
    session.wait_stdout("fixture beta reply", 1, 10).await?;
    wait_turn_finished(store, id).await?;
    session.send_line(&format!("/model {ALPHA}")).await?;
    session
        .wait_stderr(&format!("Model: {ALPHA}"), 1, 10)
        .await?;
    session.send_line("ping alpha").await?;
    session.wait_stdout("fixture alpha reply", 1, 10).await?;
    Ok(())
}

async fn plain_effort(
    world: &AcpcWorld,
    lh: &Path,
    home: &Path,
    path: &OsString,
    server: &MockServer,
) -> anyhow::Result<()> {
    let command = || {
        let mut command = world.command();
        clean_command(&mut command, home, path);
        command.current_dir(&world.workspace);
        command
    };
    let registered = run_capture(
        command().args(["harness", "add", "lh"]).arg(lh).args([
            "--arg",
            "acp",
            "--default",
            "--model",
            ALPHA,
        ]),
        15,
    )
    .await;
    assert!(registered.success(), "register lh: {registered:?}");
    let launch = || {
        let mut command = command();
        command
            .args(["--plain", "--harness", "lh", "--cwd"])
            .arg(&world.workspace);
        CliSession::spawn_command(command)
    };
    let mut session = launch()?;
    let id = session.wait_session_id(10).await?;
    let store = LocalEventStore::open(&world.data_dir).await?;
    drive_model_and_effort_switches(&mut session, &store, id).await?;
    let result = session.wait_exit(15).await?;
    assert!(result.success(), "first plain session: {}", result.stderr);
    assert_eq!(
        store.get_model_effort("lh", ALPHA).await?.as_deref(),
        Some("low")
    );
    assert_eq!(
        store.get_model_effort("lh", BETA).await?.as_deref(),
        Some("high")
    );
    let mut restarted = launch()?;
    restarted.wait_session_id(10).await?;
    restarted.send_line("restart alpha").await?;
    restarted.wait_stdout("fixture alpha reply", 1, 10).await?;
    let result = restarted.wait_exit(15).await?;
    assert!(
        result.success(),
        "restarted plain session: {}",
        result.stderr
    );
    assert_provider_saw_selected_efforts(server)?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires ACPC_LH_BIN pointing to a local or released lh executable"]
async fn lh_catalog_and_per_model_effort_survive_switch_and_restart() -> anyhow::Result<()> {
    let lh = PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
        .canonicalize()?;
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let world = AcpcWorld::new();
    let home = world.path("home");
    prepare_workspace(&world, &home, &path).await?;
    let provider = MockServer::start().await?;
    configure_mock(&provider);
    for (id, static_model) in [("alpha", "fixture-static"), ("beta", "beta-static")] {
        let url = format!("{}/{id}", provider.url);
        install_provider(
            &lh,
            &world,
            &home,
            &path,
            &url,
            ProviderFixture {
                id,
                static_model,
                dynamic_catalog: true,
            },
        )
        .await?;
    }
    probe_catalog(&lh, &world.workspace, &home, &path).await?;
    plain_effort(&world, &lh, &home, &path, &provider).await?;
    provider.shutdown().await;
    Ok(())
}
