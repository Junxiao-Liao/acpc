use super::support::*;

const ERROR_LINE: &str = "PROVIDER_429_RATE_LIMIT";

fn lead_scripts_with_timeout(final_text: &str) -> Vec<PromptScript> {
    vec![
        script(vec![
            lead_usage(),
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"label":"wedged","task":"wait too long","timeout_secs":1}),
                record_as: Some("delegate".into()),
                ..McpCallStep::default()
            }),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            lead_usage(),
            text(final_text),
            finish(),
        ]),
    ]
}

async fn spawn_failure_tui(
    world: &AcpcWorld,
    worker: &Scenario,
    lead_scripts: Vec<PromptScript>,
) -> anyhow::Result<PtySessionHandle> {
    let lead = lead_scenario(world, lead_scripts);
    let main = main_scenario(world);
    seed_harnesses(
        world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", worker, false),
        ],
    );
    mark_worker_consumer(world).await?;
    spawn_tui(
        world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        COLS,
    )
}

fn char_suffix(line: &str, skip: usize) -> String {
    line.chars().skip(skip).collect()
}

#[tokio::test]
async fn worker_error_notice_surfaces_exact_reason_everywhere() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("fail with notice", "lead-final: failure synthesized"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            Step::Notice {
                severity: "error".into(),
                title: format!("{ERROR_LINE}\nretry after resetting the provider quota"),
                description: None,
            },
            Step::Finish {
                stop_reason: Some("refusal".into()),
            },
        ],
    );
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
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "notice failure").await?;
    wait_screen(&pty, ERROR_LINE, 9).await?;
    wait_screen(&pty, "lead-final: failure synthesized", 9).await?;
    settle(300).await;

    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    assert!(
        lines.iter().any(|line| {
            line.contains('×') && line.contains("Worker") && line.contains(ERROR_LINE)
        }),
        "transcript worker failure row omitted the exact notice reason:\n{screen}"
    );
    assert!(
        lines
            .iter()
            .any(|line| char_suffix(line, 75).contains(ERROR_LINE)),
        "workers panel card omitted the exact notice reason:\n{screen}"
    );

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, ERROR_LINE, 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let error_index = lines
        .iter()
        .position(|line| line.contains(ERROR_LINE))
        .expect("worker inspector error banner");
    let task_index = lines
        .iter()
        .position(|line| line.contains("Task"))
        .expect("worker inspector task section");
    assert!(
        error_index < task_index,
        "worker inspector did not place the exact error in its top banner:\n{screen}"
    );
    let banner: String = lines[..task_index].join("\n");
    assert!(
        !banner.contains("retry after resetting"),
        "worker inspector banner leaked past the concise first error line:\n{screen}"
    );
    let subsecond = regex::Regex::new(r"(<1s|\b[0-9]+ms\b)").expect("regex");
    assert!(
        subsecond.is_match(&screen),
        "sub-second worker failure did not render a precise elapsed time:\n{screen}"
    );
    assert!(
        !screen.contains("elapsed 0s"),
        "sub-second worker failure still rendered elapsed 0s:\n{screen}"
    );

    exit_success(pty, "worker error notice TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn startup_worker_failure_surfaces_start_reason_not_timeout() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut worker = worker_scenario(&world, Vec::new());
    worker.session_new_error = Some(RpcErrorSpec {
        code: -32000,
        message: "fixture refused session startup".into(),
        data: Some(json!({"detail":"worker model unavailable"})),
    });
    let pty = spawn_failure_tui(
        &world,
        &worker,
        lead_scripts_single("start failure", "lead-final: start failure synthesized"),
    )
    .await?;
    type_prompt(&pty, "startup failure").await?;
    wait_screen(&pty, "fixture refused session startup", 9).await?;
    wait_screen(&pty, "lead-final: start failure synthesized", 9).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "worker model unavailable");
    acpc_e2e::tui_support::assert_screen(&pty, "failed to start");
    acpc_e2e::tui_support::assert_screen_absent(&pty, "timed out");

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "fixture refused session startup", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "worker model unavailable");
    acpc_e2e::tui_support::assert_screen_absent(&pty, "timed out");
    exit_success(pty, "worker startup failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn wedged_worker_timeout_surfaces_timeout_not_start_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut worker = worker_scenario(&world, Vec::new());
    worker.prompts = vec![PromptScript {
        expect_text: Some("wait too long".into()),
        ack: None,
        steps: vec![
            Step::Delay { ms: 10_000 },
            text("too late"),
            finish(),
        ],
    }];
    let pty = spawn_failure_tui(
        &world,
        &worker,
        lead_scripts_with_timeout("lead-final: timeout synthesized"),
    )
    .await?;
    type_prompt(&pty, "timeout failure").await?;
    wait_screen(&pty, "lead-final: timeout synthesized", 9).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("timed out") || screen.contains("timeout"),
        "worker timeout reason missing from transcript:\n{screen}"
    );
    assert!(
        !screen.contains("failed to start"),
        "worker timeout was misclassified as startup failure:\n{screen}"
    );

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Timeline", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("timed out") || screen.contains("timeout"),
        "worker timeout reason missing from inspector:\n{screen}"
    );
    assert!(
        !screen.contains("failed to start"),
        "worker inspector misclassified timeout as startup failure:\n{screen}"
    );
    exit_success(pty, "worker timeout failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
