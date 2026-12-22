use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{FakeVersion, PermissionStep, PromptScript, Scenario, Step};
use acpc_e2e::interactive::InteractiveRun;

fn approval_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.session_id = "approval-session".into();
    scenario.validate_prompt_shape = false;
    scenario
}

fn permission(id: &str, command: &str, expect_option_id: &str) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: "Update notes".into(),
        command: Some(command.into()),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(expect_option_id.into()),
        ..PermissionStep::default()
    })
}

fn positive_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = approval_scenario(world, version);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            permission("permission-1", "update-notes write alpha", "global"),
            permission("permission-2", "update-notes write beta", "global"),
            permission("permission-3", "wipe-notes write gamma", "deny"),
            Step::Text {
                text: "finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    scenario
}

async fn run_positive(version: FakeVersion) {
    let world = AcpcWorld::new();
    let scenario = positive_scenario(&world, version);
    world.seed_fake_harness("approval", &scenario);
    acpc_e2e::db_fixtures::set_approval_mode(&world.data_dir, "auto")
        .await
        .expect("approval mode seeded");
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "approval", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(&mut command).expect("spawn interactive acpc");
    run.write_line("hello").await.expect("write hello");
    run.wait_stderr_count("Approval: Update notes", 1, 10)
        .await
        .expect("first approval rendered");
    run.write_line("/always-this-session")
        .await
        .expect("write always");
    run.wait_stderr_count("Approval: Update notes", 2, 10)
        .await
        .expect("second approval rendered");
    run.write_line("/deny").await.expect("write deny");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(code, Some(0), "approval CLI failed: {}", run.stderr_text());
    assert_eq!(run.stdout_text(), "finished", "stdout mismatch");
    let stderr = run.stderr_text();
    assert_eq!(
        stderr.matches("Approval: Update notes").count(),
        2,
        "rendered approval count mismatch: {stderr}"
    );
    world.assert_clean_fixture();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let permission_events: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| {
            matches!(
                event["kind"].as_str(),
                Some("permission_requested") | Some("permission_resolved")
            )
        })
        .collect();
    let kinds: Vec<&str> = permission_events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    let mut expected_kinds = Vec::new();
    for _ in 0..3 {
        expected_kinds.push("permission_requested");
        expected_kinds.push("permission_resolved");
    }
    assert_eq!(
        kinds, expected_kinds,
        "permission event sequence mismatch: {events:?}"
    );
    let decisions: Vec<&str> = permission_events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("permission_resolved"))
        .filter_map(|event| event["decision"].as_str())
        .collect();
    assert_eq!(
        decisions,
        vec!["always_this_session", "approve", "deny"],
        "permission decisions mismatch"
    );
    let serialized = serde_json::to_string(&permission_events).unwrap_or_default();
    assert!(
        !serialized.contains("rawInput")
            && !serialized.contains("global")
            && !serialized.contains("notes.txt"),
        "raw permission material leaked: {serialized}"
    );
    let cards: Vec<&serde_json::Value> = permission_events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("permission_requested"))
        .map(|event| &event["card"])
        .collect();
    assert_eq!(cards.len(), 3, "permission card count mismatch");
    for card in cards {
        assert_eq!(
            card["title"].as_str(),
            Some("Update notes"),
            "card title mismatch"
        );
        assert_eq!(
            card["can_approve"].as_bool(),
            Some(true),
            "card can_approve missing"
        );
        assert_eq!(
            card["can_always_this_session"].as_bool(),
            Some(true),
            "card can_always_this_session missing"
        );
    }
}

#[tokio::test]
async fn positive_approval_flow_v1() {
    run_positive(FakeVersion::V1).await;
}

#[tokio::test]
async fn positive_approval_flow_v2() {
    run_positive(FakeVersion::V2).await;
}

#[tokio::test]
async fn transport_loss_cancels_pending_permission() {
    let world = AcpcWorld::new();
    let mut scenario = approval_scenario(&world, FakeVersion::V1);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            Step::Permission(PermissionStep {
                id: "permission-1".into(),
                title: "Update notes".into(),
                command: Some("update-notes write alpha".into()),
                no_wait: true,
                ..PermissionStep::default()
            }),
            Step::Exit { code: 0 },
        ],
    }];
    world.seed_fake_harness("approval", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "approval", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(&mut command).expect("spawn interactive acpc");
    run.write_line("hello").await.expect("write hello");
    run.wait_stderr_count("harness connection closed", 1, 15)
        .await
        .expect("transport error surfaced");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_ne!(code, Some(0), "transport loss unexpectedly succeeded");
    let stderr = run.stderr_text();
    assert!(
        stderr.contains("harness connection closed"),
        "actual transport error missing: {stderr}"
    );
    world.assert_clean_fixture();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let permission_events: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| {
            matches!(
                event["kind"].as_str(),
                Some("permission_requested") | Some("permission_resolved")
            )
        })
        .collect();
    let kinds: Vec<&str> = permission_events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        vec!["permission_requested", "permission_resolved"],
        "transport-loss permission events mismatch: {events:?}"
    );
    assert_eq!(
        permission_events[1]["decision"].as_str(),
        Some("cancel"),
        "transport-loss decision mismatch"
    );
}
