use super::support::*;

async fn focus_and_leave_workers_with_arrow_keys(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(DOWN)?;
    settle(160).await;
    pty.write(ENTER)?;
    wait_screen(pty, "▸ Workers", 4).await?;
    pty.write(ESC)?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");

    pty.write(DOWN)?;
    settle(160).await;
    pty.write(DOWN)?;
    wait_screen(pty, "▸ Workers", 4).await?;
    pty.write(ESC)?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");

    pty.write(DOWN)?;
    settle(160).await;
    pty.write(UP)?;
    settle(160).await;
    pty.write(ENTER)?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");
    assert_screen_absent(pty, "Activity");

    pty.write(DOWN)?;
    settle(160).await;
    pty.write(ESC)?;
    settle(160).await;
    pty.write(ENTER)?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");
    assert_screen_absent(pty, "Activity");

    Ok(())
}

async fn reach_workers_only_from_the_last_drawn_row(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let wrapped_draft = "n".repeat(usize::from(COLS));
    pty.write_str(&wrapped_draft)?;
    pty.write(b"\x1b[1;5H")?;
    settle(160).await;
    pty.write(DOWN)?;
    pty.write(DOWN)?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");
    pty.write(DOWN)?;
    wait_screen(pty, "▸ Workers", 4).await?;
    pty.write(ESC)?;
    settle(250).await;
    pty.write(b"\x1b[1;5F")?;
    pty.write_str(&"\x7f".repeat(wrapped_draft.len()))?;
    settle(250).await;
    assert_screen_absent(pty, "nnnn");
    Ok(())
}

async fn assert_typing_returns_to_composer(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("zyx")?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");
    assert_screen(pty, "zyx");
    for _ in 0..3 {
        pty.write(b"\x7f")?;
    }
    settle(180).await;
    assert_screen_absent(pty, "zyx");

    pty.write(DOWN)?;
    settle(160).await;
    pty.write_str("uv")?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");
    assert_screen(pty, "uv");
    for _ in 0..2 {
        pty.write(b"\x7f")?;
    }
    settle(160).await;

    Ok(())
}

async fn toggle_workers_with_badge_clicks(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let bottom = pty
        .screen_text()
        .lines()
        .last()
        .unwrap_or_default()
        .to_owned();
    let column = bottom
        .find("[Workers")
        .map(|index| bottom[..index].chars().count() as u16 + 1)
        .context("workers badge missing from bottom bar")?;
    pty.write(&mouse_click(column, ROWS))?;
    wait_screen(pty, "▸ Workers", 4).await?;
    pty.write(&mouse_click(column, ROWS))?;
    settle(250).await;
    assert_screen_absent(pty, "▸ Workers");

    Ok(())
}

#[tokio::test]
async fn workers_badge_list_and_inspector_are_keyboard_reachable() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("keyboard worker", "lead-final: keyboard worker complete"),
    );
    let worker = worker_scenario(&world, worker_success_steps(100));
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
    type_prompt(&pty, "keyboard workers").await?;
    wait_screen(&pty, "lead-final: keyboard worker complete", 10).await?;
    settle(300).await;

    focus_and_leave_workers_with_arrow_keys(&pty).await?;
    reach_workers_only_from_the_last_drawn_row(&pty).await?;
    pty.write(DOWN)?;
    settle(160).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "▸ Workers", 4).await?;
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(UP)?;
    settle(100).await;
    assert_screen(&pty, "▸ Workers");
    pty.write(ENTER)?;
    wait_screen(&pty, "Activity", 5).await?;
    assert_screen(&pty, "worker-done(model-beta): ok");

    pty.write(ESC)?;
    wait_screen(&pty, "▸ Workers", 4).await?;
    assert_screen_absent(&pty, "Activity");
    pty.write(ESC)?;
    settle(250).await;
    assert_screen_absent(&pty, "▸ Workers");

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 4).await?;
    assert_typing_returns_to_composer(&pty).await?;
    pty.write(b"\x1bW")?;
    wait_screen(&pty, "▸ Workers", 4).await?;
    pty.write(ALT_WORKERS)?;
    settle(250).await;
    assert_screen_absent(&pty, "▸ Workers");

    toggle_workers_with_badge_clicks(&pty).await?;
    exit_success(pty, "workers keyboard focus TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
