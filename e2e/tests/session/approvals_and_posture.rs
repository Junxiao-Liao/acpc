use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{FakeVersion, PermissionStep, PromptScript, Scenario, Step};
use acpc_e2e::interactive::InteractiveRun;
use serde_json::{Value, json};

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

fn assert_permission_history(events: &[Value]) {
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
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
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
    assert_permission_history(&events);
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
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("hello").await.expect("write hello");
    run.wait_stderr_count("exited with code 0", 1, 15)
        .await
        .expect("transport error surfaced");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_ne!(code, Some(0), "transport loss unexpectedly succeeded");
    let stderr = run.stderr_text();
    assert!(
        stderr.contains("exited with code 0"),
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

fn headless_permission(
    id: &str,
    command: &str,
    expected_option: &str,
    reason: Option<&str>,
) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: format!("run {command}"),
        command: Some(command.into()),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(expected_option.into()),
        expect_reason_contains: reason.map(str::to_owned),
        ..PermissionStep::default()
    })
}

fn headless_scenario(world: &AcpcWorld, version: FakeVersion, steps: Vec<Step>) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.session_id = "posture-session".into();
    scenario.validate_prompt_shape = false;
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps,
    }];
    scenario
}

async fn run_headless(
    scenario: &Scenario,
    world: &AcpcWorld,
    extra: &[String],
) -> acpc_e2e::acpc_world::Completed {
    world.seed_fake_harness("posture", scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command
        .args([
            "--harness",
            "posture",
            "--cwd",
            &workspace,
            "--prompt",
            "hello",
        ])
        .args(extra)
        .current_dir(&world.workspace);
    acpc_e2e::acpc_world::run_capture(&mut command, 15).await
}

fn permission_decisions(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .filter(|event| event["kind"].as_str() == Some("permission_resolved"))
        .filter_map(|event| event["decision"].as_str())
        .collect()
}

async fn run_allow_exec_case(version: FakeVersion) {
    let world = AcpcWorld::new();
    let scenario = headless_scenario(
        &world,
        version,
        vec![
            headless_permission("permission-status", "git status", "once", None),
            headless_permission(
                "permission-commit",
                "git commit",
                "deny",
                Some("not allowlisted by --allow-exec"),
            ),
            Step::Text {
                text: "exec posture finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    );
    let completed = run_headless(
        &scenario,
        &world,
        &["--allow-exec".into(), "git:status".into()],
    )
    .await;
    assert!(
        completed.success(),
        "allow-exec case failed for {version:?}: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "exec posture finished");
    assert!(
        completed
            .stderr
            .contains("Allowed: reading, running git:status\n"),
        "posture summary missing exec grant: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(
        permission_decisions(&events),
        vec!["approve", "deny"],
        "allow-exec decisions mismatch: {events:?}"
    );
}

#[tokio::test]
async fn allow_exec_subcommand_scope_v1() {
    run_allow_exec_case(FakeVersion::V1).await;
}

#[tokio::test]
async fn allow_exec_subcommand_scope_v2() {
    run_allow_exec_case(FakeVersion::V2).await;
}

#[tokio::test]
async fn read_only_posture_denies_unlisted_command() {
    let world = AcpcWorld::new();
    let scenario = headless_scenario(
        &world,
        FakeVersion::V1,
        vec![
            headless_permission(
                "permission-unlisted",
                "git status",
                "deny",
                Some("not allowlisted by --allow-exec"),
            ),
            Step::Text {
                text: "read-only finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    );
    let completed = run_headless(&scenario, &world, &[]).await;
    assert!(
        completed.success(),
        "read-only posture failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "read-only finished");
    assert!(
        completed.stderr.contains("Allowed: reading\n"),
        "read-only posture summary missing: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(permission_decisions(&events), vec!["deny"]);
}

#[tokio::test]
async fn allow_exec_takes_every_program_name_and_grants_all_subcommands() {
    let world = AcpcWorld::new();
    let windows_program = r"C:\Program Files\x\y.exe";
    let allowed = [
        "git status".to_owned(),
        "git commit".to_owned(),
        "g++ -c main.cpp".to_owned(),
        "'/opt/my tools/build' all".to_owned(),
        format!("'{windows_program}' run"),
    ];
    let mut steps: Vec<Step> = allowed
        .iter()
        .map(|command| headless_permission(command, command, "once", None))
        .collect();
    let not_listed = Some("not allowlisted by --allow-exec");
    let other_subcommand = format!("'{windows_program}' stop");
    steps.push(headless_permission(
        "stop",
        &other_subcommand,
        "deny",
        not_listed,
    ));
    steps.push(Step::Finish { stop_reason: None });
    let scenario = headless_scenario(&world, FakeVersion::V2, steps);
    let windows_rule = format!("{windows_program}:run");
    let flags = ["git", "g++", "/opt/my tools/build", &windows_rule]
        .map(|rule| ["--allow-exec".to_owned(), rule.to_owned()])
        .concat();
    let completed = run_headless(&scenario, &world, &flags).await;
    assert!(completed.success(), "{}", completed.stderr);
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let decisions = permission_decisions(&events);
    assert_eq!(decisions, [vec!["approve"; 5], vec!["deny"]].concat());
}

#[tokio::test]
async fn allow_exec_covers_no_second_command_in_the_text_of_the_first() {
    let world = AcpcWorld::new();
    let alone = [
        "git commit -m 'costs $5; done & paid'",
        "git commit -m \"a; b | #7\nlast line\"",
        "git commit -m \"\\$(date) is not run\"",
        "git log $BRANCH",
    ];
    let with_another = [
        "git status; make deploy",
        "git status # '\nmake deploy # '",
        "git status \"$(make deploy)\"",
        "git status \"`make deploy`\"",
        "git log 'a\\'' ; make deploy #'",
    ];
    let asked = |command: &str, option: &str, reason| {
        headless_permission(&format!("permission {command}"), command, option, reason)
    };
    let mut steps: Vec<Step> = alone.map(|command| asked(command, "once", None)).into();
    let outside = Some("outside the granted scope");
    steps.extend(with_another.map(|command| asked(command, "deny", outside)));
    steps.push(Step::Finish { stop_reason: None });
    let scenario = headless_scenario(&world, FakeVersion::V1, steps);
    let completed = run_headless(&scenario, &world, &["--allow-exec".into(), "git".into()]).await;
    assert!(completed.success(), "{}", completed.stderr);
    world.assert_clean_fixture();
}

fn write_permission(
    id: &str,
    path: &std::path::Path,
    expected_option: &str,
    reason: Option<&str>,
) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: "write file".into(),
        tool_call: Some(json!({
            "toolCallId": id,
            "kind": "edit",
            "title": "write file",
            "rawInput": {"path": path.display().to_string()},
        })),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(expected_option.into()),
        expect_reason_contains: reason.map(str::to_owned),
        ..PermissionStep::default()
    })
}

#[tokio::test]
async fn allow_write_scopes_writes_to_workspace() {
    let world = AcpcWorld::new();
    let inside = world.workspace.join("notes.txt");
    let outside = world.path("outside.txt");
    let scenario = headless_scenario(
        &world,
        FakeVersion::V1,
        vec![
            write_permission("write-inside", &inside, "once", None),
            write_permission(
                "write-outside",
                &outside,
                "deny",
                Some("outside the workspace"),
            ),
            Step::Text {
                text: "write posture finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    );
    let completed = run_headless(&scenario, &world, &["--allow-write".into()]).await;
    assert!(
        completed.success(),
        "allow-write case failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "write posture finished");
    assert!(
        completed
            .stderr
            .contains("Allowed: reading, writing in this folder\n"),
        "posture summary missing write grant: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(
        permission_decisions(&events),
        vec!["approve", "deny"],
        "write posture decisions mismatch: {events:?}"
    );
}

#[tokio::test]
async fn read_only_posture_denies_workspace_write() {
    let world = AcpcWorld::new();
    let inside = world.workspace.join("notes.txt");
    let scenario = headless_scenario(
        &world,
        FakeVersion::V1,
        vec![
            write_permission("write-inside", &inside, "deny", Some("read-only mode")),
            Step::Text {
                text: "write denied finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    );
    let completed = run_headless(&scenario, &world, &[]).await;
    assert!(
        completed.success(),
        "write denial failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "write denied finished");
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(permission_decisions(&events), vec!["deny"]);
}

#[tokio::test]
async fn dangerously_allow_all_approves_with_warning() {
    let world = AcpcWorld::new();
    let scenario = headless_scenario(
        &world,
        FakeVersion::V2,
        vec![
            headless_permission("permission-any", "unknown-tool irreversible", "once", None),
            Step::Text {
                text: "unrestricted finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    );
    let completed = run_headless(&scenario, &world, &["--dangerously-allow-all".into()]).await;
    assert!(
        completed.success(),
        "allow-all case failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "unrestricted finished");
    assert!(
        completed
            .stderr
            .contains("Warning: everything is allowed without asking (--dangerously-allow-all)"),
        "allow-all warning missing: {}",
        completed.stderr
    );
    world.assert_clean_fixture();
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(permission_decisions(&events), vec!["approve"]);
}

#[tokio::test]
async fn invalid_allow_exec_rule_is_rejected_before_launch() {
    let world = AcpcWorld::new();
    let scenario = headless_scenario(
        &world,
        FakeVersion::V1,
        vec![Step::Text {
            text: "unreached".into(),
        }],
    );
    for rule in ["git status", "git;rm", "git *", "./run $(date)", ":status"] {
        let completed =
            run_headless(&scenario, &world, &["--allow-exec".into(), rule.into()]).await;
        assert!(!completed.success(), "'{rule}' unexpectedly succeeded");
        assert!(
            completed
                .stderr
                .contains("is not a program for --allow-exec"),
            "invalid rule diagnostic mismatch: {}",
            completed.stderr
        );
    }
    assert!(
        world.fixture_diagnostics().is_empty(),
        "fixture launched for invalid rule"
    );
}
