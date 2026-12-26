use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    FakeVersion, PermissionOptionSpec, PermissionStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::interactive::InteractiveRun;
use serde_json::{Value, json};

struct AskedPermission {
    tool_call: Value,
    content: Value,
}

fn execute(raw_input: &Value) -> Value {
    json!({"toolCallId": "call", "kind": "execute", "title": "Run it", "rawInput": raw_input})
}

fn command_permissions() -> Vec<AskedPermission> {
    vec![
        AskedPermission {
            tool_call: execute(&json!({
                "command": ["bash", "-lc", "echo one\necho two"],
                "cwd": "/srv/other",
                "description": "Print two lines",
                "timeout": 5000,
                "run_in_background": true,
                "interactive": false,
                "call_id": "call-17",
                "env": {"MODE": "fast"},
            })),
            content: json!([
                {
                    "type": "command",
                    "command": {"text": "bash -lc 'echo one\necho two'"},
                    "cwd": "/srv/other",
                },
                {
                    "type": "arguments",
                    "arguments": {"text": "run_in_background: true\nenv: {\"MODE\":\"fast\"}"},
                },
                {"type": "text", "text": {"text": "Print two lines"}},
            ]),
        },
        AskedPermission {
            tool_call: execute(&json!({"command": "echo safe\u{202e}\u{1b}[2J\r\n\tdone\u{200b}"})),
            content: json!([{
                "type": "command",
                "command": {"text": "echo safe\\u{202e}\\u{1b}[2J\\r\n    done\\u{200b}"},
            }]),
        },
    ]
}

fn commands_with_more_than_the_command_text() -> Vec<AskedPermission> {
    let shown = |command: &str, arguments: &str| {
        json!([
            {"type": "command", "command": {"text": command}},
            {"type": "arguments", "arguments": {"text": arguments}},
        ])
    };
    [
        (
            json!({"command": "bash", "script": "rm -rf build"}),
            shown("bash", "script: rm -rf build"),
        ),
        (
            json!({"command": "rm", "args": "-rf build"}),
            shown("rm", "args: -rf build"),
        ),
        (
            json!({"command": "kill", "args": ["-9", 4242]}),
            shown("kill -9", "args: [\"-9\",4242]"),
        ),
        (
            json!({
                "command": ["ls"],
                "parsed_cmd": [{"type": "list_files", "cmd": "ls"}],
                "additional_permissions": {"network": true},
            }),
            shown("ls", "additional_permissions: {\"network\":true}"),
        ),
        (
            json!({"command": {"command": "make", "env": {"PATH": "/other"}}}),
            shown(
                "make",
                "command: {\"command\":\"make\",\"env\":{\"PATH\":\"/other\"}}",
            ),
        ),
    ]
    .into_iter()
    .map(|(raw_input, content)| AskedPermission {
        tool_call: execute(&raw_input),
        content,
    })
    .collect()
}

fn permissions_with_several_paths() -> Vec<AskedPermission> {
    vec![
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "edit",
                "title": "Edit src/main.rs.bak",
                "rawInput": {"file_path": "src/main.rs.bak", "old_string": "a", "new_string": "b"},
                "locations": [{"path": "src/main.rs", "line": 4}, {"path": "src/main.rs.bak"}],
            }),
            content: json!([
                {"type": "change", "path": "src/main.rs.bak", "diff": {"text": "-a\n+b"}},
                {"type": "path", "action": "edit", "path": "src/main.rs:4"},
            ]),
        },
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "delete",
                "title": "Tidy up a.txt",
                "rawInput": {"target": "a.txt"},
                "locations": [{"path": "a.txt"}],
            }),
            content: json!([
                {"type": "arguments", "arguments": {"text": "target: a.txt"}},
                {"type": "path", "action": "delete", "path": "a.txt"},
            ]),
        },
    ]
}

fn change_permissions() -> Vec<AskedPermission> {
    let old_text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";
    let new_text = old_text.replace("two", "2").replace("nine", "9");
    vec![
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "edit",
                "title": "Edit numbers.txt",
                "content": [
                    {"type": "diff", "path": "numbers.txt", "oldText": old_text, "newText": new_text},
                    {"type": "content", "content": {"type": "text", "text": "Use digits"}},
                ],
                "rawInput": {"file_path": "numbers.txt", "replace_all": true},
                "locations": [{"path": "numbers.txt", "line": 2}],
            }),
            content: json!([
                {
                    "type": "change",
                    "path": "numbers.txt",
                    "diff": {"text": " one\n-two\n+2\n three\n four\n⋮\n seven\n eight\n-nine\n+9"},
                },
                {"type": "arguments", "arguments": {"text": "replace_all: true"}},
                {"type": "text", "text": {"text": "Use digits"}},
            ]),
        },
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "edit",
                "title": "Write notes.txt",
                "rawInput": {"file_path": "notes.txt", "content": "first\nsecond\n"},
            }),
            content: json!([{
                "type": "change",
                "path": "notes.txt",
                "diff": {"text": "+first\n+second"},
            }]),
        },
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "delete",
                "title": "Clean up",
                "locations": [{"path": "a.txt"}, {"path": "b.txt"}],
            }),
            content: json!([
                {"type": "path", "action": "delete", "path": "a.txt"},
                {"type": "path", "action": "delete", "path": "b.txt"},
            ]),
        },
    ]
}

fn tool_permissions() -> Vec<AskedPermission> {
    vec![
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "other",
                "title": "mcp__tracker__create_issue",
                "rawInput": {
                    "server": "tracker",
                    "tool": "create_issue",
                    "arguments": {"title": "Broken", "body": "one\ntwo", "labels": ["bug"]},
                },
            }),
            content: json!([{
                "type": "arguments",
                "tool": "tracker · create_issue",
                "arguments": {"text": "title: Broken\nbody:\n  one\n  two\nlabels: [\"bug\"]"},
            }]),
        },
        AskedPermission {
            tool_call: json!({
                "toolCallId": "call",
                "kind": "fetch",
                "title": format!("Fetch\n{}", "x".repeat(300)),
                "rawInput": {"url": "https://example.com/page"},
            }),
            content: json!([
                {"type": "text", "text": {"text": format!("Fetch\n{}", "x".repeat(300))}},
                {"type": "arguments", "arguments": {"text": "url: https://example.com/page"}},
            ]),
        },
    ]
}

fn asking_scenario(world: &AcpcWorld, permissions: Vec<PermissionStep>) -> Scenario {
    let version = if permissions.iter().any(|step| step.subject.is_some()) {
        FakeVersion::V2
    } else {
        FakeVersion::V1
    };
    let mut scenario = standard_scenario(world, version);
    scenario.session_id = "approval-content".into();
    scenario.validate_prompt_shape = false;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: permissions
            .into_iter()
            .map(Step::Permission)
            .chain([text("finished"), finish()])
            .collect(),
    }];
    scenario
}

async fn asked_cards(permissions: Vec<PermissionStep>) -> (Vec<Value>, String) {
    let world = AcpcWorld::new();
    world.seed_fake_harness("asker", &asking_scenario(&world, permissions));
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "asker", "--cwd", &workspace, "-p", "go"]);
    let outcome = acpc_e2e::acpc_world::run_capture(&mut command, 20).await;
    assert!(outcome.success(), "run failed: {}", outcome.stderr);
    world.assert_clean_fixture();
    let session_id = acpc_e2e::session_id_from_stderr(&outcome.stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let cards = events
        .iter()
        .filter(|event| event["kind"] == "permission_requested")
        .map(|event| event["card"].clone())
        .collect();
    (cards, outcome.stderr)
}

#[tokio::test]
async fn a_card_carries_what_the_tool_call_will_do() {
    let asked = [
        command_permissions(),
        commands_with_more_than_the_command_text(),
        permissions_with_several_paths(),
        change_permissions(),
        tool_permissions(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let steps = asked
        .iter()
        .enumerate()
        .map(|(index, permission)| PermissionStep {
            id: format!("permission-{index}"),
            tool_call: Some(permission.tool_call.clone()),
            ..PermissionStep::default()
        })
        .collect();
    let (cards, stderr) = asked_cards(steps).await;
    assert_eq!(cards.len(), asked.len(), "a card is missing: {cards:?}");
    for (card, permission) in cards.iter().zip(&asked) {
        assert_eq!(
            card["content"], permission.content,
            "wrong content for {}",
            permission.tool_call
        );
    }
    let last_title = cards[cards.len() - 1]["title"].as_str().expect("title");
    assert_eq!(last_title, "Fetch…", "a long title is not a heading");
    for denied in [
        "Denied: Run it · bash -lc 'echo one …",
        "Denied: Edit numbers.txt · +2 -2 · replace_all: true\n",
        "Denied: Clean up · delete a.txt · delete b.txt\n",
        "Denied: Tidy up a.txt · target: a.txt · delete a.txt\n",
        "Denied: tracker · create_issue\n",
    ] {
        assert!(
            stderr.contains(denied),
            "{denied:?} is missing in:\n{stderr}"
        );
    }
}

#[tokio::test]
async fn a_command_request_without_a_tool_call_shows_its_command_and_folder() {
    let (cards, _) = asked_cards(vec![PermissionStep {
        id: "command".into(),
        title: "`git push`".into(),
        subject: Some(json!({"type": "command", "command": "git push", "cwd": "/srv/project"})),
        ..PermissionStep::default()
    }])
    .await;
    assert_eq!(
        cards[0]["content"],
        json!([{
            "type": "command",
            "command": {"text": "git push"},
            "cwd": "/srv/project",
        }])
    );
    assert_eq!(cards[0]["always_applies_to"], "git push …");
}

#[tokio::test]
async fn the_always_answer_repeats_a_harness_only_where_it_covers_more() {
    let named = [
        ("Always allow git push", "git push …"),
        ("Always", "git push …"),
        ("Always allow git", "git push … · Always allow git"),
    ];
    let steps = named.iter().enumerate().map(|(index, (name, _))| {
        let option = |id: &str, name: &str, kind: &str| PermissionOptionSpec {
            option_id: id.into(),
            name: name.into(),
            kind: kind.into(),
        };
        PermissionStep {
            id: format!("push-{index}"),
            tool_call: Some(execute(&json!({"command": "git push"}))),
            options: vec![
                option("yes", "Allow", "allow_once"),
                option("always", name, "allow_always"),
                option("no", "Reject", "reject_once"),
            ],
            ..PermissionStep::default()
        }
    });
    let (cards, _) = asked_cards(steps.collect()).await;
    let scopes = cards.iter().map(|card| card["always_applies_to"].as_str());
    assert!(scopes.eq(named.map(|(_, scope)| Some(scope))), "{cards:?}");
}

#[tokio::test]
async fn a_huge_request_shows_its_start_and_its_end() {
    let long = "0123456789\n".repeat(11_000);
    let huge = format!("first\n{}last", "0123456789\n".repeat(100_000));
    let paths = (0..240)
        .map(|index| json!({"path": format!("file-{index}")}))
        .collect::<Vec<_>>();
    let script = |id: &str, command: &str| PermissionStep {
        id: id.into(),
        tool_call: Some(execute(&json!({"command": command}))),
        ..PermissionStep::default()
    };
    let (cards, _) = asked_cards(vec![
        script("long", &long),
        script("huge", &huge),
        PermissionStep {
            id: "paths".into(),
            tool_call: Some(json!({
                "toolCallId": "call", "kind": "delete", "title": "Clean up", "locations": paths,
            })),
            ..PermissionStep::default()
        },
    ])
    .await;
    assert_eq!(
        cards[0]["content"][0]["command"],
        json!({"text": long.trim_end()}),
        "a long script is shown whole"
    );
    let command = &cards[1]["content"][0]["command"];
    let part = |name: &str| command[name].as_str().unwrap_or_default();
    let omitted = command["omitted_characters"].as_u64().expect("omitted") as usize;
    assert!(part("text").starts_with("first\n0123456789\n"));
    assert!(part("end").ends_with("\n0123456789\nlast"));
    assert!(part("text").len() > 60_000 && part("end").len() > 60_000);
    assert_eq!(part("text").len() + omitted + part("end").len(), huge.len());
    let deleted = cards[2]["content"].as_array().expect("deleted files");
    assert_eq!(
        deleted.last(),
        Some(&json!({"type": "more", "items": 241 - deleted.len()}))
    );
}

pub(crate) async fn ask_in_plain_mode(
    world: &AcpcWorld,
    steps: Vec<PermissionStep>,
) -> InteractiveRun {
    world.seed_fake_harness("asker", &asking_scenario(world, steps));
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "asker", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn plain acpc");
    run.write_line("go").await.expect("write prompt");
    run
}

#[tokio::test]
async fn a_request_that_nobody_can_answer_is_cancelled_and_named() {
    let world = AcpcWorld::new();
    let step = PermissionStep {
        id: "push".into(),
        tool_call: Some(execute(&json!({"command": "git push"}))),
        ..PermissionStep::default()
    };
    let mut run = ask_in_plain_mode(&world, vec![step]).await;
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    let stderr = run.stderr_text();
    assert_eq!(code, Some(0), "plain run failed: {stderr}");
    assert!(
        stderr.contains("Cancelled without an answer: Run it · git push"),
        "the cancelled request is not named:\n{stderr}"
    );
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let resolved = events
        .iter()
        .find(|event| event["kind"] == "permission_resolved")
        .expect("resolved request");
    assert_eq!(resolved["decision"], "cancel");
    assert_eq!(resolved.get("answered_by_user"), None);
}

#[tokio::test]
async fn always_is_not_offered_once_no_more_can_be_remembered() {
    const REMEMBERED: usize = 128;
    let world = AcpcWorld::new();
    let steps = (0..=REMEMBERED)
        .map(|index| PermissionStep {
            id: format!("tool-{index}"),
            tool_call: Some(execute(&json!({"command": format!("tool{index} run")}))),
            expect_outcome: Some("selected".into()),
            ..PermissionStep::default()
        })
        .collect();
    let mut run = ask_in_plain_mode(&world, steps).await;
    for index in 0..REMEMBERED {
        run.wait_stderr_count(&format!("/always-this-session (tool{index} run …)"), 1, 10)
            .await
            .expect("always is offered");
        run.write_line("/always-this-session")
            .await
            .expect("answer always");
    }
    run.wait_stderr_count(&format!("$ tool{REMEMBERED} run"), 1, 10)
        .await
        .expect("last request");
    run.wait_stderr_count("/approve, /deny, /cancel", 1, 5)
        .await
        .expect("only answers that work");
    run.write_line("/approve").await.expect("answer once");
    run.wait_stdout_text("finished", 10)
        .await
        .expect("finished");
    run.close_stdin();
    assert_eq!(run.wait_exit(15).await.expect("exit"), Some(0));
    world.assert_clean_fixture();
}
