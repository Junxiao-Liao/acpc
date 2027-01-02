use super::support::*;

async fn check_composer_has_focus(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let screen = press_and_wait_for_text(pty, ALT_WORKERS, WORKERS_LIST).await?;
    ensure!(!screen.contains("Activity"), "{screen}");
    press_and_wait_until_gone(pty, ALT_WORKERS, WORKERS_LIST).await?;
    Ok(())
}

async fn focus_and_leave_workers_with_arrow_keys(pty: &PtySessionHandle) -> anyhow::Result<()> {
    for opening_key in [ENTER, DOWN] {
        pty.write(DOWN)?;
        press_and_wait_for_text(pty, opening_key, WORKERS_LIST).await?;
        leave_workers_list(pty).await?;
    }
    for leaving_key in [UP, ESC] {
        pty.write(DOWN)?;
        pty.write(leaving_key)?;
        pty.write(ENTER)?;
        check_composer_has_focus(pty).await?;
    }
    Ok(())
}

async fn reach_workers_only_from_the_last_drawn_row(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let wrapped_draft = "n".repeat(usize::from(COLS));
    pty.write_str(&wrapped_draft)?;
    wait_until_screen(pty, "the whole wrapped draft", |screen| {
        screen.matches("nn").count() * 2 + 2 >= wrapped_draft.len()
    })
    .await?;
    pty.write(b"\x1b[1;5H")?;
    pty.write(DOWN)?;
    pty.write(DOWN)?;
    pty.write(UP)?;
    check_composer_has_focus(pty).await?;
    pty.write(DOWN)?;
    press_and_wait_for_text(pty, DOWN, WORKERS_LIST).await?;
    leave_workers_list(pty).await?;
    pty.write(b"\x1b[1;5F")?;
    let backspaces = "\x7f".repeat(wrapped_draft.len());
    press_and_wait_until_gone(pty, backspaces.as_bytes(), "nnnn").await?;
    wait_screen(pty, COMPOSER, 5).await
}

async fn check_typing_returns_to_composer(
    pty: &PtySessionHandle,
    draft: &str,
) -> anyhow::Result<()> {
    let screen = type_into_composer(pty, draft).await?;
    ensure!(!screen.contains(WORKERS_LIST), "{screen}");
    clear_composer(pty, draft).await?;
    wait_screen(pty, COMPOSER, 5).await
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
    let click = mouse_click(column, ROWS);
    press_and_wait_for_text(pty, &click, WORKERS_LIST).await?;
    press_and_wait_until_gone(pty, &click, WORKERS_LIST).await?;
    Ok(())
}

#[tokio::test]
async fn workers_badge_list_and_inspector_are_keyboard_reachable() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("keyboard worker", "lead-final: keyboard worker complete"),
    );
    let worker = worker_scenario(&world, worker_success_steps());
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
    wait_for_the_end_with(&pty, "lead-final: keyboard worker complete").await?;
    wait_screen(&pty, "[Workers 1]", 10).await?;

    focus_and_leave_workers_with_arrow_keys(&pty).await?;
    reach_workers_only_from_the_last_drawn_row(&pty).await?;
    pty.write(DOWN)?;
    press_and_wait_for_text(&pty, ENTER, WORKERS_LIST).await?;
    pty.write(DOWN)?;
    pty.write(UP)?;
    press_and_wait_until(&pty, ENTER, "the answer on the worker screen", |screen| {
        screen.contains("Activity") && screen.contains("worker-done(model-beta): ok")
    })
    .await?;
    let screen = press_and_wait_for_text(&pty, ESC, WORKERS_LIST).await?;
    ensure!(!screen.contains("Activity"), "{screen}");
    leave_workers_list(&pty).await?;

    open_workers_list(&pty).await?;
    check_typing_returns_to_composer(&pty, "zyx").await?;
    pty.write(DOWN)?;
    check_typing_returns_to_composer(&pty, "uv").await?;
    press_and_wait_for_text(&pty, b"\x1bW", WORKERS_LIST).await?;
    press_and_wait_until_gone(&pty, ALT_WORKERS, WORKERS_LIST).await?;

    toggle_workers_with_badge_clicks(&pty).await?;
    exit_success(pty, "workers keyboard focus TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
