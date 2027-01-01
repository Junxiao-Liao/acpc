use super::support::*;

const ERROR_LINE: &str = "PROVIDER_REFUSED_ANSWER";

fn lead_scripts_with_timeout(final_text: &str) -> Vec<PromptScript> {
    vec![
        script(vec![
            lead_usage(),
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"tasks":[{"label":"wedged","task":"wait too long","timeout_secs":1}]}),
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
                title: format!("{ERROR_LINE}\nask again with a shorter task"),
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
    let conversation = conversation_without_folded_messages(&screen);
    assert_screen(&pty, &format!("▸ helper × {ERROR_LINE}"));
    assert!(
        conversation.contains("× Worker · helper · failed") && !conversation.contains(ERROR_LINE),
        "the conversation should only mark the worker as failed:\n{screen}"
    );
    assert!(
        lines
            .iter()
            .any(|line| char_suffix(line, 75).contains(ERROR_LINE)),
        "workers panel card omitted the exact notice reason:\n{screen}"
    );

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Task", 5).await?;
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
        banner.contains("ask again with a shorter task"),
        "worker inspector banner omitted a part of the reason:\n{screen}"
    );
    assert!(
        !lines[task_index..]
            .iter()
            .any(|line| line.trim() == ERROR_LINE),
        "worker inspector repeated the reason in the report:\n{screen}"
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
    wait_screen(&pty, "lead-final: start failure synthesized", 9).await?;
    assert_only_marked_as_failed(&pty, "worker model unavailable");
    acpc_e2e::tui_support::assert_screen_absent(&pty, "timed out");

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Task", 5).await?;
    let inspector = joined_rows(&pty.screen_text(), usize::from(COLS));
    assert!(
        inspector.contains("worker model unavailable"),
        "{inspector}"
    );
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
        steps: vec![Step::Delay { ms: 10_000 }, text("too late"), finish()],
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
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Task", 5).await?;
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

fn joined_rows(screen: &str, columns: usize) -> String {
    screen
        .lines()
        .map(|line| char_prefix(line, columns).trim().to_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn assert_only_marked_as_failed(pty: &PtySessionHandle, reason: &str) {
    let screen = pty.screen_text();
    let conversation = joined_rows(&screen, CONVERSATION_COLS);
    assert!(
        conversation.contains("× Worker · helper · failed") && !conversation.contains(reason),
        "the conversation should only mark the worker as failed:\n{screen}"
    );
}

#[tokio::test]
async fn a_long_failure_reason_is_wrapped_without_losing_text() -> anyhow::Result<()> {
    const REASON: &str = "the selected model is not available for this account and the session was refused because the monthly quota of the organization is used up";
    let world = AcpcWorld::new();
    let mut worker = worker_scenario(&world, Vec::new());
    worker.session_new_error = Some(RpcErrorSpec {
        code: -32000,
        message: REASON.into(),
        data: None,
    });
    let pty = spawn_failure_tui(
        &world,
        &worker,
        lead_scripts_single("start failure", "lead-final: failure synthesized"),
    )
    .await?;
    type_prompt(&pty, "long failure").await?;
    wait_screen(&pty, "lead-final: failure synthesized", 9).await?;
    settle(300).await;
    assert_only_marked_as_failed(&pty, REASON);

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_for(&pty, "the whole worker screen", 5, |screen| {
        joined_rows(screen, usize::from(COLS))
            .matches(REASON)
            .count()
            == 1
    })
    .await?;
    pty.write(ESC)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    exit_success(pty, "long worker failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
