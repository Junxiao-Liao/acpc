#![cfg(unix)]

use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;

use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl};
use acpc_e2e::fake_acp_spec::{
    AttachScript, McpCallStep, PermissionStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::host_client::HostClient;
use acpc_e2e::process::CliSession;
use acpc_e2e::{process_alive, resolve_acpc_host_bin, resolve_fake_acp_bin};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

async fn launch_host(
    world: &AcpcWorld,
    shutdown_on_eof: bool,
) -> anyhow::Result<(CliSession, HostClient, String)> {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .args(["--port", "0", "--data-dir"])
        .arg(&world.data_dir)
        .arg("--workspace-root")
        .arg(&world.workspace);
    if shutdown_on_eof {
        command.arg("--shutdown-on-stdin-eof");
    }
    let mut host = CliSession::spawn_command(command)?;
    host.send_line(&token).await?;
    host.wait_stdout("\n", 1, 10).await?;
    let stdout = host.stdout_so_far();
    let listener = stdout
        .lines()
        .find_map(|line| line.strip_prefix("Listening: http://"))
        .ok_or_else(|| anyhow::anyhow!("host did not print readiness: {stdout}"))?;
    let addr: SocketAddr = listener.parse()?;
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);
    Ok((
        host,
        HostClient::new(&format!("http://{addr}"))?.with_token(&token),
        token,
    ))
}

fn seed_sidecar(world: &AcpcWorld, id: &str, default: bool) -> PathBuf {
    let pid = world.path(&format!("{id}.pid"));
    let mut fixture = Scenario::v1().named("sidecar-fixture").session(id);
    fixture.capabilities.load = true;
    fixture.pid_file = Some(pid.display().to_string());
    fixture.attach = Some(AttachScript {
        expect_session_id: Some(id.to_owned()),
        forbid_replay_from: true,
        steps: vec![finish()],
        ..AttachScript::default()
    });
    fixture.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("fixture running"),
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ],
    }];
    fixture.repeat_last_prompt = true;
    world.seed_fake_harness_as(id, &fixture, default);
    pid
}

fn read_pid(path: &Path) -> anyhow::Result<u32> {
    Ok(fs::read_to_string(path)?.trim().parse()?)
}

async fn wait_history(
    client: &HostClient,
    session_id: &str,
    predicate: impl Fn(&Value) -> bool,
) -> anyhow::Result<()> {
    timeout(Duration::from_secs(10), async {
        loop {
            let events = client.events(session_id, Some(0)).await?;
            assert_eq!(events.status, 200, "{events:?}");
            if events
                .body
                .as_array()
                .expect("event ledger")
                .iter()
                .any(&predicate)
            {
                return Ok(());
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await?
}

#[tokio::test]
async fn sidecar_eof_stops_active_and_idle_harnesses_and_preserves_replay() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for name in ["active", "idle"] {
        fs::create_dir(world.workspace.join(name))?;
    }
    let active_pid = seed_sidecar(&world, "active-fixture", true);
    let idle_pid = seed_sidecar(&world, "idle-fixture", false);
    let (host, client, token) = launch_host(&world, true).await?;
    let unauthenticated = HostClient::new(&client.base_url)?;
    assert_eq!(unauthenticated.get("/api/sessions").await?.status, 401);
    assert_eq!(
        unauthenticated
            .with_token(&"0".repeat(64))
            .get("/api/sessions")
            .await?
            .status,
        401
    );
    let empty = client.get("/api/sessions").await?;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.body, json!([]));
    let registry = client.get("/api/harnesses/registry").await?;
    assert_eq!(registry.status, 200);
    assert_eq!(registry.body, json!({"synced_at_ms":null,"agents":[]}));
    let fixture = Scenario::v1().named("sidecar-fixture");
    let probe = client.post_json("/api/harnesses/probe", json!({"command":resolve_fake_acp_bin(),"env":{"ACPC_FAKE_SCENARIO":fixture.to_json()}})).await?;
    assert_eq!(probe.status, 200, "{probe:?}");
    assert_eq!(probe.body["ok"], true, "{probe:?}");
    assert_eq!(probe.body["protocol_version"], "v1");
    assert_eq!(probe.body["agent_name"], "sidecar-fixture");

    let active = client
        .create_session(json!({"harness":"active-fixture","workspace":"active"}))
        .await?;
    let idle = client
        .create_session(json!({"harness":"idle-fixture","workspace":"idle"}))
        .await?;
    assert_eq!(active.status, 201, "{active:?}");
    assert_eq!(idle.status, 201, "{idle:?}");
    let active_id = active.body["id"].as_str().expect("active session ID");
    let idle_id = idle.body["id"].as_str().expect("idle session ID");
    assert_ne!(active_id, idle_id);
    let pids = [read_pid(&active_pid)?, read_pid(&idle_pid)?];
    assert_ne!(pids[0], pids[1]);
    assert!(pids.into_iter().all(process_alive));

    let first = client.submit_prompt(active_id, "held turn").await?;
    assert_eq!(first.status, 202, "{first:?}");
    let first_turn = first.body["turn_id"].as_str().expect("active turn ID");
    wait_history(&client, active_id, |event| {
        event["kind"] == "agent_update" && event["update"]["content"]["text"] == "fixture running"
    })
    .await?;
    let switch = client
        .post_json(
            &format!("/api/sessions/{active_id}/switch"),
            json!({"harness":"idle-fixture"}),
        )
        .await?;
    assert_eq!(switch.status, 409, "{switch:?}");
    assert_eq!(read_pid(&active_pid)?, pids[0]);
    assert_eq!(read_pid(&idle_pid)?, pids[1]);
    let second = client.submit_prompt(active_id, "queued turn").await?;
    assert_eq!(second.status, 202, "{second:?}");
    let second_turn = second.body["turn_id"].as_str().expect("queued turn ID");
    assert_ne!(first_turn, second_turn);
    wait_history(&client, active_id, |event| {
        event["kind"] == "prompt_queued" && event["turn_id"] == second_turn
    })
    .await?;

    let http = reqwest::Client::new();
    let mut stream = timeout(
        Duration::from_secs(5),
        http.get(format!(
            "{}/api/sessions/{active_id}/stream?after_seq=0",
            client.base_url
        ))
        .bearer_auth(token)
        .send(),
    )
    .await??;
    assert_eq!(stream.status(), 200);
    assert!(
        timeout(Duration::from_secs(5), stream.chunk())
            .await??
            .is_some(),
        "SSE stream did not start"
    );
    let stopped = host.wait_exit(15).await?;
    assert!(stopped.success(), "sidecar exit failed: {}", stopped.stderr);
    timeout(Duration::from_secs(5), async {
        while pids.into_iter().any(process_alive) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    timeout(Duration::from_secs(5), async {
        while let Ok(Some(_)) = stream.chunk().await {}
    })
    .await?;

    let (mut manual, client, _) = launch_host(&world, false).await?;
    manual.close_stdin();
    let sessions = client.get("/api/sessions").await?;
    assert_eq!(sessions.status, 200, "{sessions:?}");
    let ids: std::collections::BTreeSet<_> = sessions
        .body
        .as_array()
        .expect("sessions")
        .iter()
        .map(|row| row["id"].as_str().expect("session ID"))
        .collect();
    assert_eq!(ids, [active_id, idle_id].into_iter().collect());
    let replay = client.events(active_id, Some(0)).await?;
    assert_eq!(replay.status, 200, "{replay:?}");
    let rows = replay.body.as_array().expect("replay history");
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row["seq"], json!(index as i64 + 1));
    }
    let has = |kind: &str, turn: &str| {
        rows.iter()
            .any(|row| row["kind"] == kind && row["turn_id"] == turn)
    };
    assert!(
        has("prompt_cancelled", first_turn),
        "active cancellation missing: {rows:?}"
    );
    let discarded = has("queued_prompt_discarded", second_turn);
    let interrupted = has("prompt_submitted", second_turn) && has("prompt_cancelled", second_turn);
    assert_ne!(
        discarded, interrupted,
        "queued prompt was not settled exactly once: {rows:?}"
    );
    assert!(!has("prompt_finished", second_turn));
    let resumed = client
        .post_json(&format!("/api/sessions/{idle_id}/resume"), json!({}))
        .await?;
    assert_eq!(resumed.status, 201, "{resumed:?}");
    assert_eq!(resumed.body, json!({"id":idle_id}));
    let released = client.delete(&format!("/api/sessions/{idle_id}")).await?;
    assert_eq!(released.status, 204, "{released:?}");
    Ok(())
}

mod delegation {
    use super::*;

    fn script(prompt: Option<&str>, steps: Vec<Step>) -> PromptScript {
        PromptScript {
            expect_text: prompt.map(str::to_owned),
            ack: None,
            steps,
        }
    }

    fn delegate(tasks: Value) -> Step {
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: tasks,
            ..McpCallStep::default()
        })
    }

    async fn seed(world: &AcpcWorld, mut lead: Scenario, worker: Scenario) -> anyhow::Result<()> {
        fs::create_dir(world.workspace.join("project"))?;
        lead.capabilities.system_prompt = true;
        lead.capabilities.mcp_http = true;
        for (id, mut fixture) in [("lead", lead), ("worker", worker)] {
            fixture.session_id = format!("{id}-native");
            fixture.pid_file = Some(world.path(&format!("{id}.pid")).display().to_string());
            fixture.log_file = Some(world.path(&format!("{id}.log")).display().to_string());
            fixture.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
            fixture.record_prompts = true;
            world.seed_fake_harness_as(id, &fixture, id == "lead");
        }
        let result = world
            .run(
                &[
                    "fusion",
                    "set",
                    "--mode",
                    "2-tier",
                    "--lead",
                    "lead",
                    "--worker",
                    "worker",
                    "--allow-automated-workers",
                    "true",
                ],
                15,
            )
            .await;
        assert!(result.success(), "configure delegation: {result:?}");
        Ok(())
    }

    async fn create(client: &HostClient) -> anyhow::Result<String> {
        let response = client
            .create_session(json!({"harness":"lead", "workspace":"project"}))
            .await?;
        assert_eq!(response.status, 201, "{response:?}");
        Ok(response.body["id"]
            .as_str()
            .context("missing logical session ID")?
            .to_owned())
    }

    async fn submit(client: &HostClient, session: &str, input: &str) -> anyhow::Result<String> {
        let response = client.submit_prompt(session, input).await?;
        assert_eq!(response.status, 202, "{response:?}");
        Ok(response.body["turn_id"]
            .as_str()
            .context("missing turn ID")?
            .to_owned())
    }

    async fn ledger(client: &HostClient, session: &str) -> anyhow::Result<Vec<Value>> {
        let response = client.events(session, Some(0)).await?;
        assert_eq!(response.status, 200, "{response:?}");
        Ok(serde_json::from_value(response.body)?)
    }

    fn turn_event(row: &Value, kind: &str, turn: &str) -> bool {
        row["kind"] == kind && row["turn_id"] == turn
    }

    async fn stop(world: &AcpcWorld, host: CliSession) -> anyhow::Result<()> {
        let outcome = host.wait_exit(15).await?;
        assert!(
            outcome.success(),
            "orchestrated sidecar failed to stop: {}",
            outcome.stderr
        );
        let mut pids = vec![read_pid(&world.path("lead.pid"))?];
        let workers = parse_jsonl(&fs::read_to_string(world.path("worker.jsonl"))?);
        assert!(!workers.is_empty(), "no worker prompt records");
        for record in workers.iter().filter(|row| row["kind"] == "prompt") {
            pids.push(u32::try_from(
                record["pid"].as_u64().context("worker PID")?,
            )?);
        }
        timeout(Duration::from_secs(5), async {
            while pids.iter().copied().any(process_alive) {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .context("delegation left live harnesses after host EOF")?;
        for role in ["lead", "worker"] {
            let log = fs::read_to_string(world.path(&format!("{role}.log"))).unwrap_or_default();
            assert!(log.is_empty(), "{role} fixture violations: {log}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn cancel_delegated_turn_reaps_child_and_keeps_follow_up() -> anyhow::Result<()> {
        let world = AcpcWorld::new();
        let started = world.path("worker-started");
        let cancelled = world.path("worker-cancel-count");
        let mut lead = Scenario::v2();
        lead.prompts = vec![
            script(
                Some("start worker"),
                vec![delegate(json!({"task":"hold-task"})), finish()],
            ),
            script(
                Some("queued follow-up"),
                vec![text("lead follow-up final"), finish()],
            ),
        ];
        let mut worker = Scenario::v1();
        worker.cancel.count_file = Some(cancelled.display().to_string());
        worker.cancel.validate_notification = true;
        worker.cancel.validate_session_params = true;
        worker.prompts = vec![script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: "<user_task>\nhold-task\n</user_task>".into(),
                },
                Step::WriteFile {
                    path: started.display().to_string(),
                    content: "ready".into(),
                },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        )];
        seed(&world, lead, worker).await?;
        let (host, client, _) = launch_host(&world, true).await?;
        let session = create(&client).await?;
        let active = submit(&client, &session, "start worker").await?;
        timeout(Duration::from_secs(10), async {
            while !started.exists() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .context("worker never started")?;
        let pid = read_pid(&world.path("worker.pid"))?;
        assert!(process_alive(pid));
        let acknowledged = client.cancel_turn(&session, &active).await?;
        assert_eq!(acknowledged.status, 200, "{acknowledged:?}");
        assert_eq!(acknowledged.body, json!({"requested":true}));
        let follow_up = submit(&client, &session, "queued follow-up").await?;
        wait_history(&client, &session, |row| {
            turn_event(row, "prompt_finished", &follow_up)
        })
        .await?;
        let rows = ledger(&client, &session).await?;
        let cancellation = rows
            .iter()
            .position(|row| turn_event(row, "prompt_cancelled", &active))
            .context("missing cancelled lead turn")?;
        let finished = rows
            .iter()
            .position(|row| turn_event(row, "prompt_finished", &follow_up))
            .context("missing finished follow-up")?;
        assert!(cancellation < finished);
        assert!(
            !rows
                .iter()
                .any(|row| turn_event(row, "queued_prompt_discarded", &follow_up))
        );
        timeout(Duration::from_secs(5), async {
            while process_alive(pid) {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .context("cancelled worker survived until host shutdown")?;
        assert!(fs::read_to_string(cancelled)?.trim().parse::<u32>()? > 0);
        stop(&world, host).await
    }

    #[tokio::test]
    async fn simultaneous_worker_permissions_keep_distinct_origins_and_replies()
    -> anyhow::Result<()> {
        let world = AcpcWorld::new();
        let mut lead = Scenario::v2();
        lead.prompts = vec![
            script(
                Some("approve workers"),
                vec![
                    delegate(
                        json!({"tasks":[{"label":"alpha","task":"alpha task"},{"label":"beta","task":"beta task"}]}),
                    ),
                    finish(),
                ],
            ),
            script(None, vec![text("lead final after approvals"), finish()]),
        ];
        let mut worker = Scenario::v1();
        worker.prompts = vec![script(
            None,
            vec![
                Step::Permission(PermissionStep {
                    id: "shared-permission".into(),
                    title: "Fixture {{task}}".into(),
                    command: Some("echo fixture".into()),
                    expect_outcome: Some("selected".into()),
                    expect_option_id: Some("once".into()),
                    ..PermissionStep::default()
                }),
                text("{{task}} approved"),
                finish(),
            ],
        )];
        seed(&world, lead, worker).await?;
        let (host, client, _) = launch_host(&world, true).await?;
        let session = create(&client).await?;
        let active = submit(&client, &session, "approve workers").await?;
        let cards = timeout(Duration::from_secs(10), async {
            loop {
                let cards: Vec<_> = ledger(&client, &session)
                    .await?
                    .into_iter()
                    .filter(|row| row["kind"] == "permission_requested")
                    .collect();
                if cards.len() >= 2 {
                    return Ok::<_, anyhow::Error>(cards);
                }
                sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .context("did not receive both worker permission cards")??;
        assert_eq!(cards.len(), 2);
        let first = &cards[0]["card"];
        let second = &cards[1]["card"];
        assert_ne!(first["decision_id"], second["decision_id"]);
        assert!(
            first["origin"]
                .as_str()
                .is_some_and(|origin| !origin.is_empty())
        );
        assert!(
            second["origin"]
                .as_str()
                .is_some_and(|origin| !origin.is_empty())
        );
        assert_ne!(first["origin"], second["origin"]);
        for card in [first, second] {
            let decision = card["decision_id"]
                .as_str()
                .context("missing decision ID")?;
            let reply = client
                .post_json(
                    &format!("/api/sessions/{session}/permissions/{decision}"),
                    json!({"decision":"approve"}),
                )
                .await?;
            assert_eq!(reply.status, 200, "{reply:?}");
            assert_eq!(reply.body, json!({"status":"resolved"}));
        }
        wait_history(&client, &session, |row| {
            turn_event(row, "prompt_finished", &active)
        })
        .await?;
        let rows = ledger(&client, &session).await?;
        assert_eq!(
            rows.iter()
                .filter(|row| row["kind"] == "prompt_finished")
                .count(),
            1
        );
        assert!(!rows.iter().any(|row| matches!(
            row["kind"].as_str(),
            Some("prompt_cancelled" | "prompt_failed")
        )));
        for task in ["alpha task approved", "beta task approved"] {
            assert!(
                rows.iter().any(|row| row["kind"] == "orchestration_update"
                    && row["update"]["content"]["text"] == task),
                "worker output missing: {task}"
            );
        }
        stop(&world, host).await
    }
}
