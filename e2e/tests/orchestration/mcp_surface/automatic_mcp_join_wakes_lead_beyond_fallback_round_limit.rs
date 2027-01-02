use super::support::*;

const WAVES: usize = 14;
const ROOT: &str = "run the fixture waves";
const TASK: &str = "one bounded fixture task";
const REPORT: &str = "worker report";
const FINAL: &str = "all fixture waves complete";

fn delegate(wave: usize) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks":[{"label":format!("wave-{wave}"),"task":TASK}]}),
        record_as: Some("wave_delegate".into()),
        ..McpCallStep::default()
    })
}

fn wave_prompts() -> Vec<PromptScript> {
    let mut prompts = vec![PromptScript {
        expect_text: Some(ROOT.into()),
        ack: None,
        steps: vec![delegate(1), finish()],
    }];
    for wave in 1..=WAVES {
        let next = if wave == WAVES {
            text(FINAL)
        } else {
            delegate(wave + 1)
        };
        prompts.push(PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                Step::GoOnWhenEveryAgentReported,
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/".into(),
                    save_as: "wave".into(),
                }),
                Step::Record {
                    kind: "wave_join".into(),
                    data: json!({"payload":"{{var:wave}}"}),
                },
                next,
                finish(),
            ],
        });
    }
    prompts
}

fn assert_waves_joined(rows: &[Value]) -> anyhow::Result<()> {
    let operations: Vec<_> = rows
        .iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("wave_delegate" | "wave_join")))
        .collect();
    assert_eq!(operations.len(), WAVES * 2);
    let mut handles = std::collections::BTreeSet::new();
    for (wave, records) in operations.as_chunks::<2>().0.iter().enumerate() {
        let (delegated, joined) = (records[0], records[1]);
        assert_eq!(delegated["kind"], "wave_delegate");
        assert_eq!(delegated["is_error"], false, "{delegated}");
        assert!(delegated["rpc_error"].is_null(), "{delegated}");
        let delegated: DelegateOutput = serde_json::from_str(
            delegated["text"]
                .as_str()
                .context("missing delegate result")?,
        )?;
        assert_eq!(delegated.delegated.len(), 1);
        let child = &delegated.delegated[0];
        assert_eq!(child.handle, format!("wave-{}", wave + 1));
        assert_eq!(child.label, None);
        assert!(
            handles.insert(child.handle.clone()),
            "duplicate child handle"
        );
        assert_eq!(joined["kind"], "wave_join");
        let payload = &joined["payload"];
        assert_eq!(payload["complete"], true);
        assert_eq!(payload["reviews"], json!([]));
        assert_eq!(payload["still_running"], json!([]));
        let outcomes: Vec<SubagentOutcome> = serde_json::from_value(payload["outcomes"].clone())?;
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].handle, child.handle);
        assert_eq!(outcomes[0].status, AssignmentOutcomeStatus::Done);
        assert_eq!(outcomes[0].report, REPORT);
    }
    Ok(())
}

async fn assert_wave_workers(worker: &[Value]) -> anyhow::Result<()> {
    assert_eq!(
        worker
            .iter()
            .filter(|row| row["kind"] == "session_new")
            .count(),
        WAVES
    );
    let mut prompts = 0;
    for row in worker.iter().filter(|row| row["kind"] == "prompt") {
        prompts += 1;
        assert_eq!(row["text"], TASK);
        let pid = u32::try_from(row["pid"].as_u64().context("missing worker PID")?)?;
        assert!(
            acpc_e2e::process::wait_for_pid_exit(pid, 5).await,
            "worker {pid} survived the root turn"
        );
    }
    assert_eq!(prompts, WAVES);
    Ok(())
}

#[tokio::test]
async fn automatic_mcp_join_wakes_lead_beyond_fallback_round_limit() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts.extend(wave_prompts());
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![PromptScript {
        expect_text: Some(TASK.into()),
        ack: None,
        steps: vec![text(REPORT), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
        "--prompt",
        ROOT,
    ]);
    let completed = run_capture(&mut command, 40).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    assert_waves_joined(&rows)?;
    let worker = read_jsonl(&worker_records);
    assert_wave_workers(&worker).await?;
    let id = completed.session_id().context("missing logical ID")?;
    let replay = world.replay_events(&id, None).await;
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    Ok(())
}
