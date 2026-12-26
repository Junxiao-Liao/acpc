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
    let indents: Vec<usize> = lines
        .iter()
        .skip(hud_start + 1)
        .filter_map(|line| line.find("helper"))
        .collect();
    let [middle_indent, worker_indent] = indents.as_slice() else {
        panic!("the strip should show one middle agent and one worker:\n{screen}");
    };
    assert!(
        worker_indent > middle_indent,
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
    wait_screen(&pty, "Type a message", 20).await?;
    let screen = pty.screen_text();
    assert_worker_nested_below_middle(&screen);
    wait_screen(&pty, "ctx 13%", 9).await?;

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "middle/model-alpha/medium", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "worker/model-beta/medium", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "nested check");
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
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
    let screen = pty.screen_text();
    let bottom = screen.lines().last().unwrap_or_default();
    anyhow::ensure!(
        bottom.contains("mode:Manual") && bottom.contains("[Workers 1]"),
        "{screen}"
    );
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "128/1000 · 0.0020 USD", 5).await?;
    let shown: String = pty.screen_text().split_whitespace().collect();
    let folder = world.workspace.display().to_string();
    anyhow::ensure!(shown.contains(&folder), "{}", pty.screen_text());
    pty.write(ESC)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    exit_success(pty, "narrow worker header TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
