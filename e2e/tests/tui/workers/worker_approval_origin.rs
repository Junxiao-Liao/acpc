use super::support::*;

async fn look_at_the_worker_without_answering(pty: &PtySessionHandle) -> anyhow::Result<()> {
    acpc_e2e::tui_support::assert_screen(pty, "Esc Cancel");
    pty.write(ALT_WORKERS)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    acpc_e2e::tui_support::assert_screen_absent(pty, "Esc Cancel");
    pty.write(ENTER)?;
    wait_screen(pty, "running · approval needed", 5).await?;
    pty.write(ESC)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    pty.write(ESC)?;
    wait_screen(pty, "Workers  1 to approve", 5).await?;
    acpc_e2e::tui_support::assert_screen(pty, "Approval needed · Worker · helper");
    Ok(())
}

async fn world_with_an_asking_worker() -> anyhow::Result<AcpcWorld> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("approval worker", "lead-final: results synthesis"),
    );
    let ask = Step::Permission(acpc_e2e::fake_acp_spec::PermissionStep {
        id: "worker-permission".into(),
        title: "worker mutating tool".into(),
        expect_outcome: Some("selected".into()),
        ..acpc_e2e::fake_acp_spec::PermissionStep::default()
    });
    let mut steps = vec![
        text("I have to ask first."),
        Step::Update {
            update: json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "worker-permission",
                "title": "worker mutating tool",
                "status": "pending",
            }),
        },
        ask,
        text("Allowed, so I go on."),
    ];
    steps.extend(worker_success_steps(0));
    let worker = worker_scenario(&world, steps);
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    Box::pin(mark_worker_consumer(&world)).await?;
    Ok(world)
}

const LEAD_AND_WORKER: [&str; 5] = [
    "--harness",
    "lead",
    "--worker",
    "worker",
    "--allow-automated-workers",
];

#[tokio::test]
async fn worker_approval_origin() -> anyhow::Result<()> {
    let world = world_with_an_asking_worker().await?;
    let pty = spawn_tui(&world, &LEAD_AND_WORKER, COLS)?;
    type_prompt(&pty, "a5 approval").await?;
    wait_screen(&pty, "Approval needed · Worker · helper", 8).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "worker mutating tool");
    acpc_e2e::tui_support::assert_screen(&pty, "approval needed");
    settle(350).await;
    look_at_the_worker_without_answering(&pty).await?;
    settle(350).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "lead-final:", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    let screen = pty.screen_text();
    ensure!(
        screen
            .lines()
            .any(|line| char_prefix(line, 74).trim() == "I have to ask first."),
        "the message goes on behind the question:\n{screen}"
    );
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "acpc › Worker · helper", 5).await?;
    let screen = pty.screen_text();
    for whole_row in [
        "I have to ask first.",
        "Allowed, so I go on.",
        "worker-done(model-alpha): ok",
    ] {
        ensure!(
            screen.lines().any(|line| line.trim() == whole_row),
            "{whole_row:?} shares its row:\n{screen}"
        );
    }
    acpc_e2e::tui_support::close_overlay_with_esc(&pty, "acpc › Worker · helper").await?;
    exit_success(pty, "A5 approval TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn the_selected_worker_is_named_when_its_row_has_no_room() -> anyhow::Result<()> {
    let world = world_with_an_asking_worker().await?;
    let pty = spawn_sized_tui(&world, &LEAD_AND_WORKER, 60, 16)?;
    type_prompt(&pty, "a5 approval").await?;
    wait_screen(&pty, "Workers  1 to approve", 8).await?;
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers  helper · Enter details", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Workers  1 to approve", 5).await?;
    settle(350).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "lead-final:", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    exit_success(pty, "narrow approval TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
