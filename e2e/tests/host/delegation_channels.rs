use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, WorkerCommandStep, finish,
    text,
};
use acpc_e2e::host_client::launch_host;
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
    simple_join_worker, wait_until_workers_answered,
};
use anyhow::ensure;
use serde_json::json;

struct Channel {
    mcp_stdio: bool,
    delegate: Step,
}

fn delegate_and_wait(delegate: Step, gate: &Path) -> PromptScript {
    let mut steps = vec![
        delegate,
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "release".into(),
        },
    ];
    steps.extend(wait_until_workers_answered(gate, &["alpha task"]));
    steps.push(finish());
    PromptScript {
        expect_text: Some("root task".into()),
        ack: None,
        steps,
    }
}

fn join_reports() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::GoOnWhenEveryAgentReported,
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/".into(),
                save_as: "reports".into(),
            }),
            Step::Record {
                kind: "join".into(),
                data: json!({"payload":"{{var:reports}}"}),
            },
            text("joined"),
            finish(),
        ],
    }
}

async fn configure_worker(world: &AcpcWorld) -> anyhow::Result<()> {
    let configured = world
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
            10,
        )
        .await;
    ensure!(configured.success(), "{configured:?}");
    Ok(())
}

async fn delegate_from_the_host(channel: Channel) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let gate = world.workspace.join("worker-gate");
    let (mut lead, lead_log, lead_records) = orchestration_capability_scenario(
        &world,
        "lead",
        FakeVersion::V1,
        true,
        false,
        channel.mcp_stdio,
    );
    lead.expect_delegation_env = None;
    lead.prompts = vec![delegate_and_wait(channel.delegate, &gate), join_reports()];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    configure_worker(&world).await?;

    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    let session = created.body["id"].as_str().expect("session id").to_owned();
    let mut stream = client.stream_sse(&session).await?;
    let submitted = client.submit_prompt(&session, "root task").await?;
    ensure!(submitted.ok(), "{}", submitted.raw);
    let ended = stream.wait_for_json("\"kind\":\"prompt_f", 30).await?;
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());

    assert_logs_clean(&[lead_log, worker_log]);
    assert_eq!(ended["kind"], "prompt_finished", "{ended}");
    let join = read_jsonl(&lead_records)
        .into_iter()
        .find(|row| row["kind"] == "join")
        .expect("the lead never received the worker's report");
    let outcome = &join["payload"]["outcomes"][0];
    assert_eq!(outcome["status"], "done", "{join}");
    assert_eq!(outcome["report"], "alpha task answer", "{join}");
    Ok(())
}

#[tokio::test]
async fn a_host_session_delegates_over_stdio_mcp() -> anyhow::Result<()> {
    Box::pin(delegate_from_the_host(Channel {
        mcp_stdio: true,
        delegate: Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: json!({"tasks":[{"label":"alpha","task":"alpha task"}]}),
            ..McpCallStep::default()
        }),
    }))
    .await
}

#[tokio::test]
async fn a_host_session_delegates_over_the_shell_command() -> anyhow::Result<()> {
    Box::pin(delegate_from_the_host(Channel {
        mcp_stdio: false,
        delegate: Step::WorkerCommand(WorkerCommandStep {
            args: ["delegate", "--label", "alpha", "--task", "alpha task"]
                .map(str::to_owned)
                .into(),
            ..WorkerCommandStep::default()
        }),
    }))
    .await
}
