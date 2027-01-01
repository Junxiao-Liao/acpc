use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, RpcErrorSpec, Step, finish, text,
};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::orchestration_support::surface::surface_request;
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use anyhow::{Context, ensure};
use serde_json::{Value, json};

const FIRST_LIST: &str = "- beta (intelligence 4)\n- alpha (intelligence 9)";
const SECOND_LIST: &str = "- beta (intelligence 4)\n- gamma (intelligence 6)";

fn delegate(arguments: Value, record_as: &str, expect_error: bool) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments,
        record_as: Some(record_as.into()),
        expect_error,
        ..McpCallStep::default()
    })
}

fn turn(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: steps.into_iter().chain([finish()]).collect(),
    }
}

fn lead_turns() -> Vec<PromptScript> {
    vec![
        turn(vec![text("ready")]),
        turn(vec![
            Step::ExpectPromptContains {
                text: FIRST_LIST.into(),
            },
            surface_request("tools/list", "tools"),
            delegate(
                json!({"tasks":[{"label":"helper","task":"hard work","candidate":"alpha"}]}),
                "started",
                false,
            ),
        ]),
        turn(vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0/handle".into(),
                save_as: "handle".into(),
            }),
            text("it failed"),
        ]),
        turn(vec![
            Step::ExpectPromptContains {
                text: SECOND_LIST.into(),
            },
            delegate(
                json!({"tasks":[{"resume_handle":"{{var:handle}}"}]}),
                "gone",
                true,
            ),
            text("nothing to resume"),
        ]),
    ]
}

async fn save_workers(client: &HostClient, workers: Value) -> anyhow::Result<()> {
    let saved = client
        .put_json(
            "/api/settings",
            json!({
                "tier_mode": "two_tier",
                "lead_harness": "lead",
                "worker_candidates": workers,
                "allow_automated_workers": true,
            }),
        )
        .await?;
    ensure!(saved.ok(), "{}", saved.raw);
    Ok(())
}

#[tokio::test]
async fn a_running_lead_learns_which_agents_it_can_choose_now() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_turns();
    world.seed_fake_harness_as("lead", &lead, true);
    for role in ["alpha", "beta", "gamma"] {
        let (mut worker, _, _) = orchestration_scenario(&world, role, FakeVersion::V1, false);
        worker.prompts = vec![turn(vec![
            text("half done"),
            Step::Refuse(RpcErrorSpec {
                code: -32603,
                message: "the answer was cut off".into(),
                data: None,
            }),
        ])];
        world.seed_fake_harness_as(role, &worker, false);
    }
    let (host, client, _) = launch_host(&world, true).await?;
    let with_intelligence =
        |name: &str, intelligence: u8| json!({"harness_id": name, "intelligence": intelligence});
    save_workers(&client, json!([with_intelligence("alpha", 9)])).await?;
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    let session = created.body["id"].as_str().expect("session id").to_owned();
    let mut stream = client.stream_sse(&session).await?;
    for (text, workers) in [
        ("first task", json!([with_intelligence("alpha", 9)])),
        (
            "second task",
            json!([with_intelligence("beta", 4), with_intelligence("alpha", 9)]),
        ),
        (
            "third task",
            json!([with_intelligence("beta", 4), with_intelligence("gamma", 6)]),
        ),
    ] {
        save_workers(&client, workers).await?;
        let submitted = client.submit_prompt(&session, text).await?;
        ensure!(submitted.ok(), "{}", submitted.raw);
        let ended = stream.wait_for_json("\"kind\":\"prompt_f", 30).await?;
        assert_eq!(ended["kind"], "prompt_finished", "{ended}");
    }
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    assert_logs_clean(&[lead_log]);

    let rows = read_jsonl(&lead_records);
    let row = |kind: &str| {
        rows.iter()
            .find(|row| row["kind"] == kind)
            .with_context(|| format!("{kind} record missing: {rows:#?}"))
    };
    assert_eq!(
        row("tools")?["response"]["result"]["tools"][0]["inputSchema"]["properties"]["tasks"]["items"]
            ["properties"]["candidate"]["enum"],
        json!(["beta", "alpha"])
    );
    let gone = row("gone")?["text"].as_str().unwrap_or_default();
    assert!(
        gone.contains("can no longer be chosen") && gone.contains(SECOND_LIST),
        "{gone}"
    );
    Ok(())
}
