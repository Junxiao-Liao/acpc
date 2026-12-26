use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeVersion, ListPage, NativeSessionSpec, PermissionStep, PromptScript, Scenario,
    Step,
};
use serde_json::{Value, json};

fn echo_prompt(version: FakeVersion) -> PromptScript {
    let steps = match version {
        FakeVersion::V1 => vec![
            Step::Permission(PermissionStep {
                id: "permission-request".into(),
                title: "run command".into(),
                bare: true,
                expect_outcome: Some("cancelled".into()),
                ..PermissionStep::default()
            }),
            Step::Text {
                text: "echo hello".into(),
            },
            Step::Finish { stop_reason: None },
        ],
        FakeVersion::V2 => vec![
            Step::Chunks {
                pieces: vec!["echo ".into(), "hello".into()],
                message_id: None,
            },
            Step::Finish { stop_reason: None },
        ],
    };
    PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps,
    }
}

fn echo_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.prompts = vec![echo_prompt(version)];
    scenario
}

fn validate_standard_replay(events: &[Value], after_events: &[Value], session_id: &str) {
    assert_eq!(
        after_events,
        &events[2..],
        "after-seq replay did not equal events[2:]"
    );
    let seqs: Vec<i64> = events
        .iter()
        .map(|event| event["seq"].as_i64().unwrap_or(0))
        .collect();
    let expected: Vec<i64> = (1..=events.len() as i64).collect();
    assert_eq!(seqs, expected, "replay sequence mismatch");
    assert!(!events.is_empty(), "replay is empty");
    assert!(
        events
            .iter()
            .all(|event| event["logical_session_id"].as_str() == Some(session_id)),
        "replay logical session id mismatch"
    );
    assert_eq!(events[0]["kind"].as_str(), Some("session_created"));
    assert_eq!(events[1]["kind"].as_str(), Some("harness_bound"));
    assert_eq!(events[1]["harness_id"].as_str(), Some("mock"));
    assert_eq!(
        events[1]["native_session_id"].as_str(),
        Some("mock-session")
    );
    assert_eq!(events[2]["kind"].as_str(), Some("prompt_submitted"));
    assert_eq!(events[2]["text"].as_str(), Some("hello"));
    assert_eq!(
        events.last().and_then(|event| event["kind"].as_str()),
        Some("prompt_finished"),
        "last replay event was not prompt_finished"
    );
    let text: String = events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("agent_update"))
        .filter_map(|event| {
            event["update"]["content"]["text"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert!(
        text.contains("echo hello"),
        "replay agent output mismatch: {text:?}"
    );
}

async fn run_echo_case(version: FakeVersion, extra_steps: Vec<Step>) {
    let world = AcpcWorld::new();
    let mut scenario = echo_scenario(&world, version);
    if !extra_steps.is_empty() {
        scenario.prompts[0].steps.extend(extra_steps);
    }
    world.seed_fake_harness("mock", &scenario);
    let completed = world.prompt("mock", "hello").await;
    assert!(
        completed.success(),
        "acpc failed for {version:?}: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(
        completed.stdout, "echo hello",
        "stdout mismatch for {version:?}"
    );
    world.assert_clean_fixture();
    assert!(
        world.harness_closed(),
        "harness did not close for {version:?}"
    );
    let session_id = completed.session_id().expect("session id printed");
    let events = world.replay_events(&session_id, None).await;
    let after_events = world.replay_events(&session_id, Some(2)).await;
    validate_standard_replay(&events, &after_events, &session_id);
}

#[tokio::test]
async fn protocol_v1_echo() {
    run_echo_case(FakeVersion::V1, Vec::new()).await;
}

#[tokio::test]
async fn protocol_v2_echo() {
    run_echo_case(FakeVersion::V2, Vec::new()).await;
}

#[tokio::test]
async fn protocol_v2_exit_after_prompt() {
    run_echo_case(FakeVersion::V2, vec![Step::Exit { code: 0 }]).await;
}

#[tokio::test]
async fn v2_message_snapshots() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            Step::Snapshot {
                message_id: "first".into(),
                content: vec![
                    json!({"type": "text", "text": "stand\x1b"}),
                    json!({"type": "resource_link", "text": "not displayed"}),
                    json!({"type": "text", "text": "alone"}),
                ],
            },
            Step::Chunks {
                pieces: vec![" streamed".into()],
                message_id: Some("next".into()),
            },
            Step::Snapshot {
                message_id: "next".into(),
                content: vec![json!({"type": "text", "text": " streamed"})],
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    world.seed_fake_harness("mock", &scenario);
    let completed = world.prompt("mock", "hello").await;
    assert!(
        completed.success(),
        "message snapshots failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(
        completed.stdout, "standalone\n streamed",
        "snapshot stdout mismatch"
    );
    world.assert_clean_fixture();
    assert!(world.harness_closed(), "harness did not close");
}

fn native_import_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.capabilities.list = true;
    scenario.capabilities.load = true;
    scenario.forbid_session_new = true;
    scenario.prompt_at_most_once = false;
    scenario.list_pages = vec![
        ListPage {
            expect_cursor: None,
            sessions: Vec::new(),
            next_cursor: Some("second".into()),
        },
        ListPage {
            expect_cursor: Some("second".into()),
            sessions: vec![NativeSessionSpec {
                session_id: "native-import".into(),
                cwd: None,
                title: Some("Saved".into()),
            }],
            next_cursor: None,
        },
    ];
    let steps = match version {
        FakeVersion::V1 => vec![
            Step::Text {
                text: "older answer".into(),
            },
            Step::Finish { stop_reason: None },
        ],
        FakeVersion::V2 => vec![
            Step::Finish { stop_reason: None },
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
        ],
    };
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("native-import".into()),
        forbid_replay_from: version == FakeVersion::V1,
        expect_replay_from: if version == FakeVersion::V2 {
            Some(json!({"type": "start"}))
        } else {
            None
        },
        require_file: None,
        steps,
    });
    scenario
}

async fn run_native_list(version: FakeVersion) {
    let world = AcpcWorld::new();
    let scenario = native_import_scenario(&world, version);
    world.seed_fake_harness("mock", &scenario);
    let workspace = world.workspace.display().to_string();
    let completed = world
        .run_in(
            &["--harness", "mock", "--cwd", &workspace, "--list-native"],
            &world.workspace,
            15,
        )
        .await;
    assert!(
        completed.success(),
        "native list failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    let rows = acpc_e2e::acpc_world::parse_jsonl(&completed.stdout);
    assert_eq!(rows.len(), 1, "native list row count mismatch: {rows:?}");
    let row = &rows[0];
    assert_eq!(row["sessionId"].as_str(), Some("native-import"));
    assert_eq!(row["title"].as_str(), Some("Saved"));
    let cwd = row["cwd"].as_str().unwrap_or_default();
    assert!(
        std::path::Path::new(cwd).is_absolute(),
        "native list cwd not absolute: {cwd}"
    );
    assert!(
        row["updatedAt"].is_null(),
        "native list updatedAt mismatch: {row}"
    );
    world.assert_clean_fixture();
    assert!(world.harness_closed(), "native list harness did not close");
    let sessions = world.run(&["sessions"], 15).await;
    assert!(
        sessions.stdout.contains("No sessions yet"),
        "native list created a local session: {}",
        sessions.stdout
    );
}

#[tokio::test]
async fn native_list_v1() {
    run_native_list(FakeVersion::V1).await;
}

#[tokio::test]
async fn native_list_v2() {
    run_native_list(FakeVersion::V2).await;
}

#[tokio::test]
async fn native_list_unsupported() {
    let world = AcpcWorld::new();
    let scenario = echo_scenario(&world, FakeVersion::V1);
    world.seed_fake_harness("mock", &scenario);
    let workspace = world.workspace.display().to_string();
    let completed = world
        .run_in(
            &["--harness", "mock", "--cwd", &workspace, "--list-native"],
            &world.workspace,
            15,
        )
        .await;
    assert!(
        !completed.success(),
        "unsupported native list unexpectedly succeeded"
    );
    assert!(
        completed
            .stderr
            .contains("this harness does not list its sessions"),
        "unsupported native list diagnostic mismatch: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    assert!(
        world.harness_closed(),
        "unsupported native list harness did not close"
    );
    let sessions = world.run(&["sessions"], 15).await;
    assert!(
        sessions.stdout.contains("No sessions yet"),
        "unsupported native list opened the local event store: {}",
        sessions.stdout
    );
}

fn logical_resume_scenario(
    world: &AcpcWorld,
    version: FakeVersion,
    busy: bool,
    marker: &std::path::Path,
) -> Scenario {
    let mut scenario = echo_scenario(world, version);
    scenario.capabilities.load = true;
    scenario.forbid_new_when_file = Some(marker.display().to_string());
    let steps = match version {
        FakeVersion::V1 => vec![
            Step::Text {
                text: "older answer".into(),
            },
            Step::Finish { stop_reason: None },
        ],
        FakeVersion::V2 => vec![
            Step::State {
                state: if busy {
                    "running".into()
                } else {
                    "idle".into()
                },
                stop_reason: None,
            },
            Step::Finish { stop_reason: None },
        ],
    };
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("mock-session".into()),
        forbid_replay_from: true,
        expect_replay_from: None,
        require_file: Some(marker.display().to_string()),
        steps,
    });
    scenario
}

struct ResumeSeed {
    session_id: String,
    initial_events: Vec<Value>,
}

async fn prepare_logical_resume(
    version: FakeVersion,
    busy: bool,
) -> (AcpcWorld, std::path::PathBuf, ResumeSeed) {
    let world = AcpcWorld::new();
    let marker = world.path("ready-to-resume");
    let scenario = logical_resume_scenario(&world, version, busy, &marker);
    world.seed_fake_harness("mock", &scenario);
    let seed = world.prompt("mock", "hello").await;
    assert!(
        seed.success(),
        "logical resume seed failed: stderr={} fixture={}",
        seed.stderr,
        world.fixture_diagnostics()
    );
    let session_id = seed.session_id().expect("seed printed a session id");
    let initial_events = world.replay_events(&session_id, None).await;
    std::fs::write(&marker, b"ready").expect("marker");
    (
        world,
        marker,
        ResumeSeed {
            session_id,
            initial_events,
        },
    )
}

async fn run_logical_resume(version: FakeVersion) {
    let (world, _marker, seed) = prepare_logical_resume(version, false).await;
    let completed = world
        .run(&["--resume", &seed.session_id, "--prompt", "hello"], 15)
        .await;
    assert!(
        completed.success(),
        "logical resume failed for {version:?}: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    world.assert_clean_fixture();
    assert_eq!(
        completed.stdout, "echo hello",
        "logical resume stdout mismatch"
    );
    assert!(!completed.stdout.contains("older answer"));
    assert_eq!(
        completed.session_id().as_deref(),
        Some(seed.session_id.as_str()),
        "logical resume printed a different session id"
    );
    let events = world.replay_events(&seed.session_id, None).await;
    let cutover = seed.initial_events.len();
    assert_eq!(
        &events[..cutover],
        seed.initial_events.as_slice(),
        "logical resume rewrote canonical history before the cutover"
    );
    let suffix = &events[cutover..];
    assert!(!suffix.is_empty(), "logical resume suffix empty");
    assert_eq!(suffix[0]["kind"].as_str(), Some("prompt_submitted"));
    let cursor_events = world
        .replay_events(&seed.session_id, Some(cutover as i64))
        .await;
    assert_eq!(
        cursor_events, suffix,
        "cursor replay did not equal the resume suffix"
    );
    let created = events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("session_created"))
        .count();
    assert_eq!(created, 1, "logical resume duplicated session_created");
    let bindings: Vec<&Value> = events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("harness_bound"))
        .collect();
    assert_eq!(
        bindings.len(),
        1,
        "logical resume duplicated harness bindings"
    );
    let cwd = bindings[0]["cwd"].as_str().unwrap_or_default();
    assert!(
        std::path::Path::new(cwd).is_absolute(),
        "harness binding workspace not absolute"
    );
    let historical: String = events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("agent_update"))
        .filter_map(|event| {
            event["update"]["content"]["text"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert!(
        !historical.contains("older answer"),
        "historical native attach output was persisted"
    );
    assert!(
        historical.contains("echo hello"),
        "resumed prompt output was not persisted"
    );
}

#[tokio::test]
async fn logical_resume_v1() {
    run_logical_resume(FakeVersion::V1).await;
}

#[tokio::test]
async fn logical_resume_v2() {
    run_logical_resume(FakeVersion::V2).await;
}

#[tokio::test]
async fn logical_resume_busy_v2() {
    let (world, _marker, seed) = prepare_logical_resume(FakeVersion::V2, true).await;
    let completed = world
        .run(&["--resume", &seed.session_id, "--prompt", "hello"], 15)
        .await;
    assert!(
        !completed.success(),
        "busy logical resume unexpectedly succeeded"
    );
    assert!(
        completed
            .stderr
            .contains("the session is still working in the harness"),
        "busy logical resume diagnostic mismatch: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    let events = world.replay_events(&seed.session_id, None).await;
    assert_eq!(
        events, seed.initial_events,
        "busy logical resume changed canonical history"
    );
}

#[tokio::test]
async fn logical_resume_workspace_mismatch() {
    let (world, _marker, seed) = prepare_logical_resume(FakeVersion::V1, false).await;
    let other = world.path("other");
    std::fs::create_dir_all(&other).expect("other dir");
    let other_text = other.display().to_string();
    let completed = world
        .run(
            &[
                "--resume",
                &seed.session_id,
                "--cwd",
                &other_text,
                "--prompt",
                "hello",
            ],
            15,
        )
        .await;
    assert!(
        !completed.success(),
        "workspace-mismatched logical resume unexpectedly succeeded"
    );
    assert!(
        completed
            .stderr
            .contains("the saved folder of this session is not the folder of the harness"),
        "workspace mismatch diagnostic mismatch: {}",
        completed.stderr
    );
    let events = world.replay_events(&seed.session_id, None).await;
    assert_eq!(
        events, seed.initial_events,
        "workspace-mismatched logical resume changed canonical history"
    );
}

#[tokio::test]
async fn exit_during_prompt_v2() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: Some(false),
        steps: vec![Step::Exit { code: 0 }],
    }];
    world.seed_fake_harness("mock", &scenario);
    let completed = world.prompt("mock", "hello").await;
    assert!(
        !completed.success(),
        "acpc unexpectedly succeeded when the child exited during an active prompt"
    );
    assert!(
        completed.stderr.contains("exited with code 0"),
        "exit-during-prompt stderr lacked process exit detail: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    if let Some(session_id) = completed.session_id() {
        let events = world.replay_events(&session_id, None).await;
        assert_eq!(
            events.last().and_then(|event| event["kind"].as_str()),
            Some("prompt_failed"),
            "exit-during-prompt replay did not end in prompt_failed: {events:?}"
        );
    }
}

#[tokio::test]
async fn replay_unknown_session_and_negative_cursor() {
    let world = AcpcWorld::new();
    let unknown = "00000000-0000-0000-0000-000000000000";
    let unknown_completed = world.replay(unknown, None).await;
    assert!(
        !unknown_completed.success(),
        "unknown replay session unexpectedly succeeded"
    );
    let negative_completed = world.replay(unknown, Some(-1)).await;
    assert!(
        !negative_completed.success(),
        "negative replay cursor unexpectedly succeeded"
    );
}
