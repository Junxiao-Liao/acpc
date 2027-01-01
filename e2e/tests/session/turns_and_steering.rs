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
    run.wait_stderr_count("Queued\n", 2, 10)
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
                Some("session_created" | "harness_bound" | "agent_update")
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
async fn many_messages_wait_and_run_in_their_order() {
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
    for index in 1..=40 {
        payload.push_str(&format!("queued-{index}\n"));
    }
    run.write_str(&payload).await.expect("write payload");
    run.wait_stderr_count("Queued\n", 41, 10)
        .await
        .expect("every message waits");
    run.send_sigint();
    run.close_stdin();
    let code = run.wait_exit(30).await.expect("exit");
    assert_eq!(code, Some(0), "queue run failed: {}", run.stderr_text());
    let stderr = run.stderr_text();
    assert!(!stderr.contains("Not queued:"), "{stderr}");
    world.assert_clean_fixture();
    let count = std::fs::read_to_string(&count_path).unwrap_or_default();
    assert_eq!(count, "1", "active turn cancellation not confirmed");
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
        ("prompt_queued", 41),
        ("prompt_submitted", 41),
        ("prompt_cancel_requested", 1),
        ("prompt_cancelled", 1),
        ("prompt_finished", 40),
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
    let submitted: Vec<&str> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .filter_map(|event| event["text"].as_str())
        .collect();
    let written: Vec<&str> = payload.lines().collect();
    assert_eq!(submitted, written, "waiting prompts ran in another order");
}

#[tokio::test]
async fn a_waiting_prompt_goes_to_the_restarted_harness() {
    let world = AcpcWorld::new();
    let release = world.path("close-now");
    let mut scenario = turns_scenario(&world, FakeVersion::V1);
    let ends_during_the_turn = PromptScript {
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
    };
    scenario.prompts_by_task = [("first".to_owned(), vec![ends_during_the_turn])].into();
    scenario.repeat_last_prompt = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Text {
                text: "second answer".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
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
    run.wait_stderr_count("Queued\n", 2, 10)
        .await
        .expect("second prompt queued");
    std::fs::write(&release, b"close").expect("release marker");
    let answered = run.wait_stdout_text("second answer", 15).await;
    assert!(answered.is_ok(), "{answered:?}: {}", run.stderr_text());
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_ne!(code, Some(0), "a lost answer was reported as success");
    let stderr = run.stderr_text();
    assert!(stderr.contains("exited with code 0"), "{stderr}");
    world.assert_clean_fixture();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let about_prompts = events
        .iter()
        .filter_map(|event| Some((event["kind"].as_str()?, event["turn_id"].as_str()?)))
        .collect::<Vec<_>>();
    let [(_, first), .., (_, second)] = about_prompts[..] else {
        panic!("{events:?}");
    };
    assert_eq!(
        about_prompts,
        [
            ("prompt_queued", first),
            ("prompt_submitted", first),
            ("prompt_queued", second),
            ("prompt_failed", first),
            ("prompt_submitted", second),
            ("prompt_finished", second),
        ],
        "{events:?}"
    );
}

#[tokio::test]
async fn v2_transient_idle_before_message_does_not_end_turn_early() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: Some(true),
        steps: vec![
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "user_message_chunk",
                    "content": {"type": "text", "text": "hello"},
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "thinking"},
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tool-1",
                    "kind": "read",
                    "title": "Read file",
                    "status": "in_progress",
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tool-1",
                    "status": "completed",
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Text {
                text: "delayed final answer".into(),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
        ],
    }];
    world.seed_fake_harness("turns", &scenario);
    let completed = world.prompt("turns", "hello").await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "delayed final answer");
    world.assert_clean_fixture();
}

#[tokio::test]
async fn v2_transient_idle_during_tool_after_preamble_waits_for_final_message() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: Some(true),
        steps: vec![
            Step::Text {
                text: "checking".into(),
            },
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tool-2",
                    "kind": "read",
                    "title": "Read file",
                    "status": "in_progress",
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Update {
                update: serde_json::json!({
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tool-2",
                    "status": "completed",
                }),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            Step::Text {
                text: "done".into(),
            },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
        ],
    }];
    world.seed_fake_harness("turns", &scenario);
    let completed = world.prompt("turns", "hello").await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "checking\ndone");
    world.assert_clean_fixture();
}
