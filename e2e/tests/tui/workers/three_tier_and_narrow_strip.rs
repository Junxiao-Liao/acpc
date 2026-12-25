use super::support::*;

pub fn middle_scenario(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = base_scenario(world, "middle");
    scenario.capabilities.mcp_http = true;
    scenario.repeat_last_prompt = true;
    scenario.prompts = prompts;
    scenario
}

fn assert_worker_nested_below_middle(screen: &str) {
    let lines: Vec<&str> = screen.lines().collect();
    let hud_start = lines
        .iter()
        .position(|line| line.trim().starts_with("Workers "))
        .unwrap_or(0);
    let hud_lines: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .skip(hud_start + 1)
        .map(|(index, line)| (index, *line))
        .collect();
    let middle_rows: Vec<(usize, &str)> = hud_lines
        .iter()
        .copied()
        .filter(|(_, line)| line.contains("Middle · helper"))
        .collect();
    let worker_rows: Vec<(usize, &str)> = hud_lines
        .iter()
        .copied()
        .filter(|(_, line)| line.contains("Worker · helper"))
        .collect();
    assert!(
        !middle_rows.is_empty() && !worker_rows.is_empty(),
        "3-tier worker rows missing:\n{screen}"
    );
    let (middle_row, middle_line) = middle_rows[0];
    let (worker_row, worker_line) = worker_rows[0];
    assert!(
        worker_row > middle_row,
        "worker row is not tree-ordered below middle:\n{screen}"
    );
    assert!(
        worker_line.find("Worker · helper").unwrap_or(0)
            > middle_line.find("Middle · helper").unwrap_or(0),
        "nested worker row is not indented below middle:\n{screen}"
    );
}

#[tokio::test]
async fn three_tier_and_narrow_strip() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let middle = middle_scenario(
        &world,
        vec![
            script(vec![delegate("helper", "nested check"), finish()]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                text("middle-done: ok"),
                finish(),
            ]),
        ],
    );
    let worker = worker_scenario(&world, worker_success_steps(800));
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("middle", &middle, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--middle",
            "middle",
            "--middle-model",
            "model-alpha",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        80,
    )?;
    type_prompt(&pty, "a5 nested").await?;
    wait_screen(&pty, "lead-final:", 9).await?;
    wait_screen(&pty, COMPOSER, 20).await?;
    let screen = pty.screen_text();
    assert_worker_nested_below_middle(&screen);
    wait_screen(&pty, "128/1000", 9).await?;

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "middle/model-alpha/medium", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "worker/model-beta/medium", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "nested check");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    exit_success(pty, "A5 narrow 3-tier TUI").await?;
    assert_logs_clean(&world, &["lead", "middle", "worker"]);
    Ok(())
}

#[tokio::test]
async fn a_narrow_worker_screen_breaks_its_header_between_words() -> anyhow::Result<()> {
    const NARROW_COLS: u16 = 60;
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check header", "lead-final: header checked"),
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
        NARROW_COLS,
    )?;
    type_prompt(&pty, "narrow header").await?;
    wait_screen(&pty, "lead-final: header checked", 9).await?;
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "128/1000 · 0.0020 USD", 5).await?;
    wait_screen(&pty, &world.workspace.display().to_string(), 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    exit_success(pty, "narrow worker header TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
