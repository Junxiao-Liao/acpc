use super::slash_command_aliases::type_text;
use super::support::*;

fn command(name: &str, description: &str, hint: Option<&str>) -> serde_json::Value {
    let mut row = json!({"name": name, "description": description});
    if let Some(hint) = hint {
        row["input"] = json!({"hint": hint});
    }
    row
}

fn command_rows(include_late: bool) -> Vec<serde_json::Value> {
    let mut rows = vec![
        command(
            "models",
            "Search the harness model catalog",
            Some("<query>"),
        ),
        command("help", "Harness-native help", None),
        command("compact", "Compact harness context", Some("<instructions>")),
        command("plan", "Create a harness execution plan", None),
    ];
    if include_late {
        rows.push(command("latecmd", "Late live harness command", None));
    }
    rows
}

fn available_commands_update() -> serde_json::Value {
    json!({
        "sessionUpdate": "available_commands_update",
        "availableCommands": command_rows(true),
    })
}

fn harness_command_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.controls.available_commands = command_rows(false);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("load commands".into()),
            ack: None,
            steps: vec![
                Step::Update {
                    update: available_commands_update(),
                },
                text("commands loaded"),
                finish(),
            ],
        },
        echo_prompt_script(),
    ];
    scenario.repeat_last_prompt = true;
    scenario
}

fn live_harness_command_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = harness_command_scenario(world);
    scenario.capabilities.mcp_http = true;
    scenario.prompts[0].steps = vec![
        Step::Update {
            update: available_commands_update(),
        },
        Step::WaitFile {
            path: world.path("live-commands-gate").display().to_string(),
            timeout_ms: Some(20_000),
        },
        text("commands loaded"),
        finish(),
    ];
    scenario
}

fn popup_rows(screen: &str) -> Vec<String> {
    screen
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            if !trimmed.starts_with('│') {
                return None;
            }
            let row = trimmed
                .trim_start_matches('│')
                .trim()
                .trim_start_matches('▸')
                .trim()
                .to_owned();
            row.starts_with('/').then_some(row)
        })
        .collect()
}

async fn wait_popup_row(
    pty: &PtySessionHandle,
    needle: &str,
) -> anyhow::Result<(usize, String, Vec<String>)> {
    let index_in = |rows: &[String]| rows.iter().position(|row| row.contains(needle));
    let screen = wait_until_screen(pty, &format!("the command row {needle:?}"), |screen| {
        index_in(&popup_rows(screen)).is_some()
    })
    .await?;
    let rows = popup_rows(&screen);
    let index = index_in(&rows).unwrap_or_default();
    Ok((index, rows[index].clone(), rows))
}

#[tokio::test]
async fn slash_harness_commands_fuzzy_badged_and_dispatchable() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = harness_command_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    send_and_wait_for_the_end(&pty, "load commands", "commands loaded").await?;

    pty.write_str("/")?;
    let (_, models_row, _) = wait_popup_row(&pty, "/models").await?;
    assert_screen(&pty, "─ main commands ─");
    assert!(
        !models_row.contains("[main]"),
        "the section already names the harness: {models_row}"
    );
    assert!(
        models_row.contains("Search the harness model catalog"),
        "harness command description is clipped: {models_row}"
    );
    wait_popup_row(&pty, "/main:help").await?;
    wait_popup_row(&pty, "/latecmd").await?;
    clear_composer(&pty, "/").await?;

    type_text(&pty, "/mod").await?;
    wait_popup_row(&pty, "/tiers").await?;
    let (_, models_row, _) = wait_popup_row(&pty, "/models").await?;
    assert!(
        models_row.contains("main"),
        "harness models row lacks its source badge: {models_row}"
    );
    clear_composer(&pty, "/mod").await?;

    type_text(&pty, "/help").await?;
    let (_, row, rows) = wait_popup_row(&pty, "/main:help").await?;
    assert!(
        row.contains("Harness-native help"),
        "colliding harness help row is incomplete: {row}; rows {rows:?}"
    );
    focus_row_down(&pty, "/main:help", rows.len()).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "echo(model-alpha): /help", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;

    for (message, answer) in [
        ("/main:clear now", "echo(model-alpha): /clear now"),
        ("/compact deep", "echo(model-alpha): /compact deep"),
    ] {
        send_and_wait_for_the_end(&pty, message, answer).await?;
    }

    exit_success(pty, "harness slash command TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn slash_harness_command_update_is_live_in_orchestration_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = live_harness_command_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let configured = world
        .run_in(
            &[
                "fusion",
                "set",
                "--mode",
                "2",
                "--lead",
                "main",
                "--worker",
                "worker",
                "--allow-automated-workers",
                "true",
            ],
            &world.workspace,
            10,
        )
        .await;
    assert!(
        configured.success(),
        "orchestration fixture configuration failed: {configured:?}"
    );
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "load commands").await?;
    pty.write_str("/")?;
    let (_, row, _) = wait_popup_row(&pty, "/latecmd").await?;
    assert!(
        row.contains("Late live harness command"),
        "live orchestration command row is incomplete: {row}"
    );
    clear_composer(&pty, "/").await?;
    std::fs::write(world.path("live-commands-gate"), "go")?;
    wait_screen(&pty, "commands loaded", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    type_text(&pty, "/late").await?;
    wait_popup_row(&pty, "/latecmd").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "echo(model-alpha): /latecmd", 8).await?;

    exit_success(pty, "orchestration slash command update TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

fn single_command_scenario(world: &AcpcWorld, name: &str, command_name: &str) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.controls.available_commands = vec![command(
        command_name,
        &format!("{name} harness command"),
        None,
    )];
    scenario
}

#[tokio::test]
async fn switching_lead_harness_replaces_stale_slash_commands() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let main = single_command_scenario(&world, "main", "firstcmd");
    let lead = single_command_scenario(&world, "lead", "secondcmd");
    world.seed_fake_harness("main", &main);
    world.seed_fake_harness_as("lead", &lead, false);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    send_and_wait_for_the_end(&pty, "warm up", "echo(model-alpha): warm up").await?;
    type_text(&pty, "/").await?;
    wait_popup_row(&pty, "/firstcmd").await?;
    clear_composer(&pty, "/").await?;

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "lead  ", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Switched to lead", 8).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, COMPOSER, 5).await?;

    type_text(&pty, "/").await?;
    wait_popup_row(&pty, "/secondcmd").await?;
    let rows = popup_rows(&pty.screen_text());
    assert!(
        !rows.iter().any(|row| row.contains("/firstcmd")),
        "stale main harness command survived the lead switch: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.contains("/secondcmd") && row.contains("lead")),
        "replacement lead command is missing or unbadged: {rows:?}"
    );

    exit_success(pty, "harness switch slash command TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
