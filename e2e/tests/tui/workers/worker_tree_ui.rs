use super::support::*;

pub fn char_suffix(line: &str, skip: usize) -> String {
    line.chars().skip(skip).collect()
}

fn assert_tree_and_hud(pty: &PtySessionHandle) {
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let conversation = conversation_without_folded_messages(&screen);
    let left: Vec<&str> = conversation.lines().collect();
    let right: Vec<String> = lines.iter().map(|line| char_suffix(line, 75)).collect();
    assert!(
        left.iter()
            .any(|line| line.contains("✓ Worker · helper · done")),
        "inline worker anchor missing:\n{screen}"
    );
    for progress in ["worker-done", "worker tool", "worker inspects"] {
        assert!(
            !left.iter().any(|line| line.contains(progress)),
            "the conversation shows {progress:?} of the worker:\n{screen}"
        );
    }
    let row_pattern = regex::Regex::new(r"\d+m?s").expect("regex");
    assert!(
        right
            .iter()
            .any(|part| part.contains("✓ helper") && row_pattern.is_match(part)),
        "right workers HUD row missing:\n{screen}"
    );
    assert!(
        right.iter().any(|part| part.contains("ctx 13%")),
        "worker scoped usage missing from HUD:\n{screen}"
    );
    assert!(
        screen.contains("ctx 13%  0.0120 USD") && !screen.contains("256/2000"),
        "lead context usage missing from footer:\n{screen}"
    );
}

async fn exercise_inspector(pty: &PtySessionHandle) -> anyhow::Result<()> {
    acpc_e2e::waiting::wait_until_ended_work_would_be_hidden().await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("│ Workers") || format!("\n{screen}").contains("\n Workers"),
        "workers pane auto-hid despite topology visibility:\n{screen}"
    );

    open_workers_list(pty).await?;
    press_and_wait_for_text(pty, ENTER, "Activity").await?;
    for marker in [
        "Worker · helper",
        "worker/model-beta/medium",
        "ctx 128/1000",
        "Task",
        "Report",
        "worker inspects the task",
        "✓ worker tool",
        "worker-done",
    ] {
        wait_screen(pty, marker, 5).await?;
    }
    acpc_e2e::tui_support::assert_screen_absent(pty, "[completed]");
    let screen = pty.screen_text();
    for once in ["Worker · helper", "worker-done", "Report"] {
        assert_eq!(
            screen.matches(once).count(),
            1,
            "the worker screen repeats {once:?}:\n{screen}"
        );
    }
    press_and_wait_until_gone(pty, ESC, "Activity").await?;
    leave_workers_list(pty).await
}

async fn exercise_mouse_probe(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let screen = pty.screen_text();
    let mut target: Option<(u16, u16)> = None;
    for (row, line) in screen.lines().enumerate() {
        if let Some(col) = line.find("✓ Worker · helper") {
            target = Some((col as u16 + 1, row as u16 + 1));
            break;
        }
    }
    let (click_col, click_row) = target.context("clickable inline worker anchor missing")?;
    pty.write(&mouse_click(click_col, click_row))?;
    wait_screen(pty, "Activity", 5).await?;
    let screen = press_and_wait_until_gone(pty, ESC, "Activity").await?;
    let mut worker_row: Option<u16> = None;
    for (row, line) in screen.lines().enumerate() {
        if char_suffix(line, 75).contains("✓ helper") {
            worker_row = Some(row as u16 + 1);
            break;
        }
    }
    let worker_row = worker_row.context("workers pane row missing for drag probe")?;
    pty.write(&mouse_drag_rows(78, worker_row, 105, worker_row + 3))?;
    let copy_toast = regex::Regex::new(r"Copied (?:(\d+) lines, )?(\d+) characters")?;
    let screen =
        wait_until_screen(pty, "the copy toast", |screen| copy_toast.is_match(screen)).await?;
    let copied = copy_toast
        .captures(&screen)
        .context("workers pane drag produced no copy toast")?;
    let drag_lines = copied
        .get(1)
        .map_or(Ok(1), |lines| lines.as_str().parse::<usize>())?;
    let drag_chars: usize = copied[2].parse()?;
    assert!(
        drag_lines <= 4,
        "drag escaped the workers pane rows: {}\n{screen}",
        &copied[0]
    );
    assert!(
        drag_chars <= drag_lines * 36,
        "dragged text leaked outside the workers pane: {}\n{screen}",
        &copied[0]
    );
    Ok(())
}

async fn verify_replayed_worker_tree(world: &AcpcWorld) -> anyhow::Result<()> {
    let replay_flags = &[
        "--worker",
        "worker",
        "--worker-model",
        "model-beta",
        "--allow-automated-workers",
        "--continue",
    ];
    let pty = spawn_tui(world, replay_flags, COLS)?;
    wait_screen(&pty, "Worker · helper", 6).await?;
    open_workers_list(&pty).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "Worker · hel");
    press_and_wait_for_text(&pty, ENTER, "worker/model-beta/medium").await?;
    acpc_e2e::tui_support::assert_screen(&pty, "check pty");
    acpc_e2e::tui_support::assert_screen(&pty, "worker-done(model-beta): ok");
    press_and_wait_until_gone(&pty, ESC, "worker/model-beta/medium").await?;
    exit_success(pty, "A5 replayed worker tree TUI").await?;
    Ok(())
}

#[tokio::test]
async fn worker_tree_ui() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let worker_may_finish = world.path("worker-may-finish");
    let worker = worker_scenario(&world, worker_success_steps_after(&worker_may_finish));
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
    let flags = &[
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--worker-model",
        "model-beta",
        "--allow-automated-workers",
    ];
    let pty = spawn_tui(&world, flags, COLS)?;
    type_prompt(&pty, "a5 tree").await?;
    wait_screen(&pty, "worker tool", 8).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "running");
    std::fs::write(&worker_may_finish, "")?;
    wait_for_the_end_with(&pty, "lead-final:").await?;
    wait_until_screen(&pty, "worker anchor terminal state", |screen| {
        screen
            .lines()
            .any(|line| line.contains('✓') && line.contains("Worker · helper"))
    })
    .await?;
    wait_screen(&pty, "0.0120 USD", 8).await?;
    assert_tree_and_hud(&pty);
    exercise_inspector(&pty).await?;
    exercise_mouse_probe(&pty).await?;
    exit_success(pty, "A5 worker tree TUI").await?;
    verify_replayed_worker_tree(&world).await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
