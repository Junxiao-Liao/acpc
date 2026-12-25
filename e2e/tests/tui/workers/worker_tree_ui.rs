use super::support::*;

pub fn char_suffix(line: &str, skip: usize) -> String {
    line.chars().skip(skip).collect()
}

fn assert_tree_and_hud(pty: &PtySessionHandle) {
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let left: Vec<String> = lines.iter().map(|line| char_prefix(line, 74)).collect();
    let right: Vec<String> = lines.iter().map(|line| char_suffix(line, 75)).collect();
    assert!(
        left.iter().any(|line| line.contains('✓')
            && line.contains("Worker · helper")
            && line.contains("check pty")
            && line.contains("1 tool")),
        "inline worker anchor missing:\n{screen}"
    );
    assert!(
        left.iter()
            .any(|line| line.contains('↳') && line.contains("worker-done")),
        "inline worker activity detail missing:\n{screen}"
    );
    let standalone: Vec<&String> = left
        .iter()
        .filter(|line| line.trim() == "worker-done(model-beta): ok")
        .collect();
    assert_eq!(
        standalone.len(),
        1,
        "worker report missing or duplicated in transcript:\n{screen}"
    );
    assert!(
        !left
            .iter()
            .any(|line| line.contains("worker-done") && line.contains("lead/")),
        "worker answer attributed to the lead:\n{screen}"
    );
    let row_pattern = regex::Regex::new(r"\d+m?s").expect("regex");
    assert!(
        right
            .iter()
            .any(|part| part.contains("✓ helper") && row_pattern.is_match(part)),
        "right workers HUD row missing:\n{screen}"
    );
    assert!(
        right.iter().any(|part| part.contains("128/1000")),
        "worker scoped usage missing from HUD:\n{screen}"
    );
    assert!(
        screen.contains("ctx 256/2000"),
        "lead context usage missing from footer:\n{screen}"
    );
    assert!(
        screen.contains("0.0120 USD"),
        "rolled-up tree cost missing from footer:\n{screen}"
    );
}

async fn exercise_inspector(pty: &PtySessionHandle) -> anyhow::Result<()> {
    settle(9000).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("│ Workers") || format!("\n{screen}").contains("\n Workers"),
        "workers pane auto-hid despite topology visibility:\n{screen}"
    );

    pty.write(ALT_WORKERS)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "Live activity", 5).await?;
    for marker in [
        "Worker · helper",
        "worker/model-beta/medium",
        "ctx 128/1000",
        "Task",
        "Report",
        "worker inspects the task",
        "worker tool",
        "completed",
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
    pty.write(ESC)?;
    wait_screen(pty, COMPOSER, 5).await?;
    Ok(())
}

async fn exercise_mouse_probe(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let screen = pty.screen_text();
    let mut target: Option<(u16, u16)> = None;
    for (row, line) in screen.lines().enumerate() {
        if let Some(col) = line.find('↳')
            && line.contains("worker-done")
        {
            target = Some((col as u16 + 1, row as u16 + 1));
            break;
        }
    }
    let (click_col, click_row) = target.context("clickable inline worker anchor missing")?;
    pty.write(&mouse_click(click_col, click_row))?;
    wait_screen(pty, "Live activity", 5).await?;
    pty.write(ESC)?;
    wait_screen(pty, COMPOSER, 5).await?;

    let screen = pty.screen_text();
    let mut worker_row: Option<u16> = None;
    for (row, line) in screen.lines().enumerate() {
        if char_suffix(line, 75).contains("✓ helper") {
            worker_row = Some(row as u16 + 1);
            break;
        }
    }
    let worker_row = worker_row.context("workers pane row missing for drag probe")?;
    pty.write(&mouse_drag_rows(78, worker_row, 105, worker_row + 3))?;
    settle(500).await;
    let screen = pty.screen_text();
    let copied = regex::Regex::new(r"Copied \((\d+) line\(s\), (\d+) chars\)")
        .expect("regex")
        .captures(&screen)
        .context("workers pane drag produced no copy toast")?;
    let drag_lines: usize = copied[1].parse()?;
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
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "Worker · hel");
    pty.write(ENTER)?;
    wait_screen(&pty, "worker/model-beta/medium", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "check pty");
    acpc_e2e::tui_support::assert_screen(&pty, "worker-done(model-beta): ok");
    pty.write(ESC)?;
    settle(200).await;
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
    let worker = worker_scenario(&world, worker_success_steps(800));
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
    wait_screen(&pty, "lead-final:", 8).await?;
    wait_for(&pty, "worker anchor terminal state", 8, |screen| {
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
