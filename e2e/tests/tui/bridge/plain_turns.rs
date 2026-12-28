use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::bridge_host::{BridgedWork, FakeBridgeHost};
use acpc_e2e::fake_acp_spec::{
    FakeModelSpec, FakeOptionSpec, FakeVersion, PermissionStep, PromptScript, Scenario, Step,
    finish, text,
};
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::orchestration_support::read_jsonl;
use serde_json::json;
use tokio_tungstenite::tungstenite::Message;

fn permission(id: &str, option: &str) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: format!("Update {id}"),
        command: Some(format!("update-notes {id}")),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(option.into()),
        ..PermissionStep::default()
    })
}

pub fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn mode(id: &str) -> FakeOptionSpec {
    FakeOptionSpec {
        value: id.into(),
        name: id.into(),
        description: None,
        group: None,
    }
}

fn scenario(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.validate_prompt_shape = false;
    scenario.prompt_at_most_once = false;
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    scenario.record_config_options = true;
    scenario.controls.models = ["alpha", "beta"]
        .map(|id| FakeModelSpec {
            id: id.into(),
            name: id.into(),
            description: None,
        })
        .into();
    scenario.controls.current_model = "alpha".into();
    scenario.controls.effort_options = vec![mode("low"), mode("high")];
    scenario.controls.current_effort = "low".into();
    scenario.controls.modes = vec![mode("ask"), mode("bypassPermissions")];
    scenario.controls.current_mode = "ask".into();
    scenario.prompts = prompts;
    scenario
}

pub async fn bridged_plain_session(
    world: &AcpcWorld,
    prompts: Vec<PromptScript>,
) -> anyhow::Result<(InteractiveRun, BridgedWork)> {
    let (run, mut work) = registering_plain_session(world, prompts).await?;
    work.confirm_registration().await?;
    Ok((run, work))
}

async fn registering_plain_session(
    world: &AcpcWorld,
    prompts: Vec<PromptScript>,
) -> anyhow::Result<(InteractiveRun, BridgedWork)> {
    world.seed_fake_harness("bridged", &scenario(world, prompts));
    let host = FakeBridgeHost::bind().await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "bridged"])
        .args(["--remote-control", &host.origin])
        .args(["--remote-control-token", "plain-turn-token"]);
    let run = InteractiveRun::spawn(command)?;
    let work = host.receive_registration().await?;
    assert_eq!(work.authorization, "Bearer plain-turn-token");
    Ok((run, work))
}

#[tokio::test]
async fn the_web_can_answer_and_steer_a_running_plain_turn() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::write(world.workspace.join("notes.md"), "notes")?;
    let (mut run, mut work) = bridged_plain_session(
        &world,
        vec![
            script(vec![
                permission("first", "once"),
                permission("second", "once"),
                text("first answer"),
                finish(),
            ]),
            script(vec![
                permission("third", "once"),
                text("second answer"),
                finish(),
            ]),
        ],
    )
    .await?;
    run.write_line("hello").await?;
    let asked = work.wait_event("permission_requested").await?;

    let files = work
        .request(json!({"type":"search_files","q":"notes","limit":5}))
        .await?;
    assert_eq!(files["ok"], true, "{files}");
    for change in [
        json!({"type":"set_model","model_id":"beta"}),
        json!({"type":"set_thought_level","thought_level":"high"}),
    ] {
        let reply = work.request(change.clone()).await?;
        assert_eq!(reply["ok"], true, "{change}: {reply}");
    }
    let queued = work
        .request(json!({"type":"submit_prompt","text":"and then"}))
        .await?;
    assert_eq!(queued["ok"], true, "{queued}");

    let approved = work
        .request(json!({
            "type":"resolve_permission",
            "decision_id":asked["card"]["decision_id"],
            "decision":"approve",
        }))
        .await?;
    assert_eq!(approved["payload"]["status"], "resolved", "{approved}");
    let asked = work.wait_event("permission_requested").await?;
    let bypass = work
        .request(json!({"type":"set_mode","mode_id":"bypassPermissions"}))
        .await?;
    assert_eq!(
        bypass["payload"]["mode_id"], "bypassPermissions",
        "{bypass}"
    );
    work.request(json!({
        "type":"resolve_permission",
        "decision_id":asked["card"]["decision_id"],
        "decision":"approve",
    }))
    .await?;

    run.wait_stdout_text("second answer", 10).await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    assert_eq!(
        run.stderr_count("Approval: Update third"),
        0,
        "the mode chosen on the web did not reach the next turn: {}",
        run.stderr_text()
    );
    let changes: Vec<_> = read_jsonl(&world.path("records.jsonl"))
        .into_iter()
        .filter(|row| row["kind"] == "set_config")
        .map(|row| row["value"].clone())
        .collect();
    assert_eq!(
        changes,
        [json!("bypassPermissions"), json!("beta"), json!("high")]
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn the_web_can_cancel_a_plain_turn_that_waits_for_an_approval() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let waiting = Step::Permission(PermissionStep {
        id: "waiting".into(),
        title: "Update waiting".into(),
        command: Some("update-notes waiting".into()),
        expect_outcome: Some("cancelled".into()),
        ..PermissionStep::default()
    });
    let (mut run, mut work) = bridged_plain_session(
        &world,
        vec![
            script(vec![
                waiting,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ]),
            script(vec![text("still here"), finish()]),
        ],
    )
    .await?;
    run.write_line("hello").await?;
    let started = work.wait_event("prompt_submitted").await?;
    work.wait_event("permission_requested").await?;
    let cancelled = work
        .request(json!({"type":"cancel_turn","turn_id":started["turn_id"]}))
        .await?;
    assert_eq!(cancelled["payload"]["requested"], true, "{cancelled}");
    work.wait_event("prompt_cancelled").await?;
    work.request(json!({"type":"submit_prompt","text":"again"}))
        .await?;
    run.wait_stdout_text("still here", 10).await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_huge_answer_reaches_the_web_shortened() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answer = "every word counts ".repeat(40_000);
    let (mut run, mut work) = bridged_plain_session(
        &world,
        vec![
            script(vec![text(&answer), finish()]),
            script(vec![text("short answer"), finish()]),
        ],
    )
    .await?;
    run.write_line("hello").await?;
    let shown = work
        .wait_for("the start of the answer", |message| {
            message.to_string().contains("every word counts every word")
        })
        .await?
        .to_string();
    assert!(
        shown.contains("[The rest is only on the computer that runs this session.]"),
        "{}",
        shown.chars().take(400).collect::<String>()
    );
    work.wait_event("prompt_finished").await?;
    run.write_line("again").await?;
    work.wait_for("the next answer", |message| {
        message.to_string().contains("short answer")
    })
    .await?;
    run.wait_stdout_text("short answer", 10).await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn large_pictures_of_a_tool_are_left_out_whole() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let picture = |uri: &str| {
        json!({"type": "content", "content": {
            "type": "image", "mimeType": "image/png", "uri": uri, "data": "iVBORw0K".repeat(80_000),
        }})
    };
    let look = Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "look",
            "title": "Look at both pages",
            "status": "completed",
            "content": [
                picture("file:///shots/first.png"),
                picture("file:///shots/second.png"),
                {"type": "content", "content": {"type": "text", "text": "two pages look fine"}},
            ],
        }),
    };
    let prompts = vec![script(vec![look, text("looked"), finish()])];
    let (mut run, mut work) = bridged_plain_session(&world, prompts).await?;
    run.write_line("hello").await?;
    let shown = work
        .wait_for("the call with pictures", |message| {
            message.to_string().contains("two pages look fine")
        })
        .await?
        .to_string();
    assert_eq!(shown.matches(r#""omitted":true"#).count(), 2, "{shown}");
    for kept in ["first.png", "second.png", "image/png"] {
        assert!(shown.contains(kept), "{kept} is missing: {shown}");
    }
    for cut in ["iVBORw0K", "The rest is only on the computer"] {
        assert!(!shown.contains(cut), "{cut} was sent");
    }
    work.wait_event("prompt_finished").await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn the_computer_is_heard_while_a_large_event_is_on_its_way() -> anyhow::Result<()> {
    const PIECE_BYTES: usize = 256 * 1024;
    let world = AcpcWorld::new();
    let answer = "every word counts ".repeat(100_000);
    let prompts = vec![script(vec![text(&answer), finish()])];
    let (mut run, mut work) = registering_plain_session(&world, prompts).await?;
    work.confirm_with_larger_messages().await?;
    run.write_line("hello").await?;
    let mut pings = 0;
    let event = loop {
        match work.next_frame().await? {
            Message::Ping(_) => pings += 1,
            Message::Text(message) if message.len() > PIECE_BYTES => break message,
            _ => {}
        }
    };
    assert!(event.contains(&answer), "the answer was changed");
    assert_eq!(pings, event.len() / PIECE_BYTES);
    run.wait_stdout_text("every word counts", 10).await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}
