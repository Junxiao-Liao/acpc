use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PermissionStep, PromptScript, Step, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
};
use anyhow::ensure;
use serde_json::{Value, json};

const COORDINATOR: &str = "You are the lead coordinator";
const FLEXIBLE: &str = "You are the lead: own decisions";

fn edit(id: &str, option: &str) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: "Edit notes".into(),
        tool_call: Some(json!({
            "toolCallId": id,
            "title": "Edit notes",
            "kind": "edit",
            "locations": [{"path": "notes.md"}],
        })),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(option.into()),
        ..PermissionStep::default()
    })
}

fn turn(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: steps.into_iter().chain([text("done"), finish()]).collect(),
    }
}

async fn save(client: &HostClient, settings: Value) -> anyhow::Result<()> {
    let saved = client.put_json("/api/settings", settings).await?;
    ensure!(saved.ok(), "{}", saved.raw);
    Ok(())
}

async fn told_about_the_change(system_prompt: bool) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, true, false);
    lead.capabilities.system_prompt = system_prompt;
    lead.prompts = vec![
        turn(Vec::new()),
        turn(vec![edit("coordinator-edit", "deny")]),
        turn(Vec::new()),
        turn(Vec::new()),
    ];
    let (worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let (host, client, _) = launch_host(&world, true).await?;
    save(
        &client,
        json!({
            "tier_mode": "two_tier",
            "lead_harness": "lead",
            "worker_candidates": [{"harness_id": "worker"}],
            "allow_automated_workers": true,
        }),
    )
    .await?;
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    let session = created.body["id"].as_str().expect("session id").to_owned();
    let mut stream = client.stream_sse(&session).await?;
    for (text, policy) in [
        ("first task", "flexible"),
        ("second task", "coordinator"),
        ("third task", "coordinator"),
        ("fourth task", "flexible"),
    ] {
        save(&client, json!({"delegation_policy": policy})).await?;
        let submitted = client.submit_prompt(&session, text).await?;
        ensure!(submitted.ok(), "{}", submitted.raw);
        let ended = stream.wait_for_json("\"kind\":\"prompt_f", 30).await?;
        assert_eq!(ended["kind"], "prompt_finished", "{ended}");
    }
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    assert_logs_clean(&[lead_log]);

    let prompts: Vec<String> = read_jsonl(&lead_records)
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .map(|row| row["text"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(prompts.len(), 4, "{prompts:#?}");
    assert_eq!(
        prompts[0].contains(FLEXIBLE),
        !system_prompt,
        "{prompts:#?}"
    );
    assert!(
        prompts[1].contains(COORDINATOR) && prompts[1].contains("second task"),
        "{prompts:#?}"
    );
    assert_eq!(prompts[2], "third task");
    assert!(prompts[3].contains(FLEXIBLE), "{prompts:#?}");
    Ok(())
}

#[tokio::test]
async fn a_running_lead_follows_a_changed_setup() -> anyhow::Result<()> {
    Box::pin(told_about_the_change(false)).await
}

#[tokio::test]
async fn a_running_lead_with_a_system_prompt_follows_a_changed_setup() -> anyhow::Result<()> {
    Box::pin(told_about_the_change(true)).await
}
