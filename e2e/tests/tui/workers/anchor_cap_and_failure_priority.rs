use super::support::*;

pub fn delegate_batch(tasks: &[(&str, &str)]) -> Step {
    let entries: Vec<Value> = tasks
        .iter()
        .map(|(label, task)| json!({"label": label, "task": task}))
        .collect();
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks": entries}),
        record_as: Some("delegate".into()),
        ..McpCallStep::default()
    })
}

fn batch_then_failing_lead_prompts() -> Vec<PromptScript> {
    vec![
        script(vec![
            lead_usage(),
            delegate_batch(&[
                ("w1", "batch task 1"),
                ("w2", "batch task 2"),
                ("w3", "batch task 3"),
                ("w4", "batch task 4"),
            ]),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            lead_usage(),
            delegate("w5", "fail worker"),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            lead_usage(),
            text("lead-final: results synthesis"),
            finish(),
        ]),
    ]
}

fn batch_worker_steps() -> Vec<Step> {
    vec![
        worker_thought(),
        worker_tool("running"),
        worker_usage(),
        worker_tool("completed"),
        Step::Chunks {
            pieces: vec!["batch-done: {{task}}".into()],
            message_id: Some("{{task}}".into()),
        },
        Step::Update {
            update: json!({
                "sessionUpdate": "agent_message",
                "messageId": "fail worker",
                "content": Value::Null,
            }),
        },
        finish(),
    ]
}

#[tokio::test]
async fn anchor_cap_and_failure_priority() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(&world, batch_then_failing_lead_prompts());
    let worker = worker_scenario(&world, batch_worker_steps());
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "a5 batch").await?;
    wait_screen(&pty, "lead-final:", 10).await?;
    wait_screen(&pty, COMPOSER, 10).await?;
    wait_for(&pty, "failed worker terminal rows", 6, |screen| {
        let left: Vec<String> = screen.lines().map(|line| char_prefix(line, 76)).collect();
        left.iter().any(|line| line.contains("× w5 failed"))
            && left
                .iter()
                .any(|line| line.contains("the agent's answer was empty"))
    })
    .await?;
    let mut found_anchor = {
        let screen = pty.screen_text();
        screen
            .lines()
            .map(|line| char_prefix(line, 76))
            .any(|line| line.contains("× Worker · w5"))
    };
    for _ in 0..10 {
        if found_anchor {
            break;
        }
        pty.write(PAGE_UP)?;
        settle(120).await;
        let screen = pty.screen_text();
        if screen
            .lines()
            .map(|line| char_prefix(line, 76))
            .any(|line| line.contains("× Worker · w5"))
        {
            found_anchor = true;
        }
    }
    let screen = pty.screen_text();
    assert!(
        found_anchor,
        "failed worker anchor missing from transcript scrollback:\n{screen}"
    );
    let pane_workers: usize = ["w1", "w2", "w3", "w4", "w5"]
        .iter()
        .filter(|name| {
            screen.lines().any(|line| {
                line.contains(&format!("↳ ✓ {name}")) || line.contains(&format!("↳ × {name}"))
            })
        })
        .count();
    assert_eq!(
        pane_workers, 5,
        "workers pane does not track all batch workers:\n{screen}"
    );
    assert!(
        screen.lines().any(|line| line.contains("↳ × w5")),
        "failed worker not marked in workers pane:\n{screen}"
    );
    exit_success(pty, "A5 anchor cap TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
