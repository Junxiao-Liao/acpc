use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Scenario, Step};
use acpc_e2e::interactive::{InteractiveRun, wait_for_file};

fn turns_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.session_id = "turn-session".into();
    scenario.prompt_at_most_once = false;
    scenario.validate_prompt_shape = false;
    scenario.validate_turn_serial = true;
    scenario.cancel.validate_notification = true;
    scenario.cancel.validate_session_params = true;
    scenario.cancel.expect_prompt_count = 1;
    scenario.cancel.count_file = Some(world.path("cancel-count").display().to_string());
    scenario
}

#[cfg(unix)]
fn cancel_prompts(world: &AcpcWorld) -> Vec<PromptScript> {
    vec![
        PromptScript {
            expect_text: Some("first".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: world.path("first-dispatched").display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        PromptScript {
            expect_text: Some("second".into()),
            ack: None,
            steps: vec![
                Step::Text {
                    text: "second answer".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ]
}

#[cfg(unix)]
async fn run_cancel_case(version: FakeVersion) {
    let world = AcpcWorld::new();
    let marker = world.path("first-dispatched");
    let count_path = world.path("cancel-count");
    let mut scenario = turns_scenario(&world, version);
    scenario.prompts = cancel_prompts(&world);
    world.seed_fake_harness("turns", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "turns", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("first").await.expect("write first");
    wait_for_file(&marker, 10)
        .await
        .expect("first prompt dispatched");
    run.write_line("second").await.expect("write second");
    run.wait_stderr_count("Prompt queued", 2, 10)
        .await
        .expect("second prompt queued");
    run.send_sigint();
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(
        code,
        Some(0),
        "queued cancellation failed: {}",
        run.stderr_text()
    );
    assert_eq!(
        run.stdout_text(),
        "second answer",
        "queued cancellation stdout mismatch"
    );
    world.assert_clean_fixture();
    let count = std::fs::read_to_string(&count_path).unwrap_or_default();
    assert_eq!(count, "1", "session/cancel was not sent exactly once");
    let stderr = run.stderr_text();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let turn_events: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| {
            !matches!(
                event["kind"].as_str(),
                Some("session_created") | Some("harness_bound") | Some("agent_update")
            )
        })
        .collect();
    let kinds: Vec<&str> = turn_events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        vec![
            "prompt_queued",
            "prompt_submitted",
            "prompt_queued",
            "prompt_cancel_requested",
            "prompt_cancelled",
            "prompt_submitted",
            "prompt_finished",
        ],
        "turn event order mismatch: {events:?}"
    );
    let first = turn_events[0]["turn_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let second = turn_events[2]["turn_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        !first.is_empty() && !second.is_empty() && first != second,
        "turn ids not stable and distinct"
    );
    let actual_ids: Vec<&str> = turn_events
        .iter()
        .map(|event| event["turn_id"].as_str().unwrap_or_default())
        .collect();
    let expected_ids: Vec<&str> = vec![
        first.as_str(),
        first.as_str(),
        second.as_str(),
        first.as_str(),
        first.as_str(),
        second.as_str(),
        second.as_str(),
    ];
    assert_eq!(actual_ids, expected_ids, "turn id sequence mismatch");
    assert_eq!(turn_events[0]["text"].as_str(), Some("first"));
    assert_eq!(turn_events[2]["text"].as_str(), Some("second"));
    assert!(
        !events
            .iter()
            .any(|event| event["kind"].as_str() == Some("queued_prompt_discarded")),
        "ordinary queued turn was discarded"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn cancel_queued_turn_v1() {
    run_cancel_case(FakeVersion::V1).await;
}

#[cfg(unix)]
#[tokio::test]
async fn cancel_queued_turn_v2() {
    run_cancel_case(FakeVersion::V2).await;
}

#[cfg(unix)]
#[tokio::test]
async fn queue_capacity_overflow() {
    let world = AcpcWorld::new();
    let count_path = world.path("cancel-count");
    let mut scenario = turns_scenario(&world, FakeVersion::V1);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("first".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: world.path("first-dispatched").display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::Text {
                    text: "echo {{prompt_text}}".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("turns", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "turns", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    let mut payload = String::from("first\n");
    for index in 1..18 {
        payload.push_str(&format!("queued-{index}\n"));
    }
    run.write_str(&payload).await.expect("write payload");
    run.wait_stderr_count("Prompt not queued:", 1, 10)
        .await
        .expect("overcapacity rejection");
    run.send_sigint();
    run.close_stdin();
    let code = run.wait_exit(30).await.expect("exit");
    assert_eq!(code, Some(0), "capacity run failed: {}", run.stderr_text());
    let stderr = run.stderr_text();
    assert!(
        stderr.contains("Prompt not queued: queued prompt limit reached"),
        "overcapacity rejection missing: {stderr}"
    );
    assert_eq!(
        stderr.matches("Prompt not queued:").count(),
        1,
        "unexpected rejection count"
    );
    world.assert_clean_fixture();
    let count = std::fs::read_to_string(&count_path).unwrap_or_default();
    assert_eq!(
        count, "1",
        "active turn cancellation not confirmed after overcapacity input"
    );
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let mut counts = std::collections::HashMap::new();
    for event in &events {
        if let Some(kind) = event["kind"].as_str() {
            *counts.entry(kind.to_owned()).or_insert(0usize) += 1;
        }
    }
    let expected = [
        ("session_created", 1),
        ("harness_bound", 1),
        ("prompt_queued", 17),
        ("prompt_submitted", 17),
        ("prompt_cancel_requested", 1),
        ("prompt_cancelled", 1),
        ("prompt_finished", 16),
    ];
    for (kind, count) in expected {
        assert_eq!(
            counts.get(kind).copied().unwrap_or(0),
            count,
            "{kind} count mismatch: {counts:?}"
        );
    }
    assert!(
        !counts.contains_key("queued_prompt_discarded"),
        "waiting prompts were discarded"
    );
}

#[tokio::test]
async fn transport_loss_discards_waiting_prompts() {
    let world = AcpcWorld::new();
    let release = world.path("close-now");
    let prompt_count_path = world.path("prompt-count");
    let mut scenario = turns_scenario(&world, FakeVersion::V1);
    scenario.prompt_count_file = Some(prompt_count_path.display().to_string());
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("first".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: world.path("first-dispatched").display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitFile {
                    path: release.display().to_string(),
                    timeout_ms: Some(30_000),
                },
                Step::Exit { code: 0 },
            ],
        },
        PromptScript {
            expect_text: Some("second".into()),
            ack: None,
            steps: vec![
                Step::Text {
                    text: "second answer".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    world.seed_fake_harness("turns", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "turns", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("first").await.expect("write first");
    wait_for_file(&world.path("first-dispatched"), 10)
        .await
        .expect("first prompt dispatched");
    run.write_line("second").await.expect("write second");
    run.wait_stderr_count("Prompt queued", 2, 10)
        .await
        .expect("second prompt queued");
    std::fs::write(&release, b"close").expect("release marker");
    run.wait_stderr_count("exited with code 0", 1, 15)
        .await
        .expect("transport-loss error surfaced");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_ne!(code, Some(0), "transport-loss run unexpectedly succeeded");
    let stderr = run.stderr_text();
    assert!(
        stderr.contains("exited with code 0"),
        "transport-loss error missing: {stderr}"
    );
    world.assert_clean_fixture();
    let prompt_count = std::fs::read_to_string(&prompt_count_path).unwrap_or_default();
    assert_eq!(
        prompt_count, "1",
        "waiting prompt was dispatched after transport loss"
    );
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let turn_events: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| {
            !matches!(
                event["kind"].as_str(),
                Some("session_created") | Some("harness_bound") | Some("agent_update")
            )
        })
        .collect();
    let kinds: Vec<&str> = turn_events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        vec![
            "prompt_queued",
            "prompt_submitted",
            "prompt_queued",
            "prompt_failed",
            "queued_prompt_discarded",
        ],
        "transport-loss queue event order mismatch: {events:?}"
    );
    assert_eq!(
        turn_events[2]["turn_id"].as_str(),
        turn_events[4]["turn_id"].as_str(),
        "discarded turn id mismatch"
    );
}

#[tokio::test]
async fn unresponsive_native_steer_times_out_cancels_and_reprompts() {
    let world = AcpcWorld::new();
    let marker = world.path("steer-timeout-turn-active");
    let steer_count_path = world.path("steer-timeout-count");
    let mut scenario = turns_scenario(&world, FakeVersion::V2);
    scenario.capabilities.mid_turn_steer = true;
    scenario.steer.accept = true;
    scenario.steer.response_delay_ms = 15_000;
    scenario.steer.validate_session_params = true;
    scenario.steer.count_file = Some(steer_count_path.display().to_string());
    scenario.prompt_at_most_once = false;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("start".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: marker.display().to_string(),
                    content: "active".into(),
                },
                Step::WaitSteer { count: Some(1) },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        PromptScript {
            expect_text: Some("correct course".into()),
            ack: None,
            steps: vec![
                Step::Text {
                    text: "fallback answer".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    world.seed_fake_harness("turns", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "turns", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("start").await.expect("write start");
    wait_for_file(&marker, 10)
        .await
        .expect("initial prompt dispatched");
    let started = std::time::Instant::now();
    run.write_line("correct course")
        .await
        .expect("write steering input");
    run.wait_stdout_text("fallback answer", 14)
        .await
        .expect("steering timeout did not reprompt");
    assert!(
        started.elapsed().as_secs() < 14,
        "steering fallback exceeded the timeout bound"
    );
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(
        code,
        Some(0),
        "steering timeout run failed: {}",
        run.stderr_text()
    );
    world.assert_clean_fixture();
    assert_eq!(
        std::fs::read_to_string(&steer_count_path).unwrap_or_default(),
        "1"
    );
    let stderr = run.stderr_text();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let kinds: Vec<&str> = events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .filter(|kind| kind.starts_with("prompt_"))
        .collect();
    assert!(
        kinds
            .iter()
            .filter(|kind| **kind == "prompt_cancelled")
            .count()
            == 1,
        "active turn was not cancelled exactly once: {events:?}"
    );
    assert_eq!(kinds.last(), Some(&"prompt_finished"), "{events:?}");
    let submissions: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("prompt_submitted"))
        .collect();
    assert_eq!(submissions.len(), 2, "{events:?}");
    assert_eq!(submissions[1]["text"].as_str(), Some("correct course"));
}
