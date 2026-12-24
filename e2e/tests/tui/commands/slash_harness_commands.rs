use super::slash_command_aliases::{clear_composer, type_text};
use super::support::*;

fn command(name: &str, description: &str, hint: Option<&str>) -> serde_json::Value {
    let mut row = json!({"name": name, "description": description});
    if let Some(hint) = hint {
        row["input"] = json!({"hint": hint});
    }
    row
}

fn harness_command_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.controls.available_commands = vec![
        command("models", "Search the harness model catalog", Some("<query>")),
        command("help", "Harness-native help", None),
        command("compact", "Compact harness context", Some("<instructions>")),
        command("plan", "Create a harness execution plan", None),
    ];
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("load commands".into()),
            ack: None,
            steps: vec![
                Step::Update {
                    update: json!({
                        "sessionUpdate": "available_commands_update",
                        "availableCommands": [
                            command("models", "Search the harness model catalog", Some("<query>")),
                            command("help", "Harness-native help", None),
                            command("compact", "Compact harness context", Some("<instructions>")),
                            command("plan", "Create a harness execution plan", None),
                            command("latecmd", "Late live harness command", None),
                        ],
                    }),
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
    for _ in 0..50 {
        let rows = popup_rows(&pty.screen_text());
        if let Some(index) = rows.iter().position(|row| row.contains(needle)) {
            let row = rows[index].clone();
            return Ok((index, row, rows));
        }
        settle(100).await;
    }
    anyhow::bail!(
        "slash popup row {needle:?} did not appear; rows {:?}; screen:\n{}",
        popup_rows(&pty.screen_text()),
        pty.screen_text()
    )
}

async fn clear_input(pty: &PtySessionHandle, len: usize) -> anyhow::Result<()> {
    clear_composer(pty, len).await?;
    settle(200).await;
    Ok(())
}

#[tokio::test]
async fn slash_harness_commands_fuzzy_badged_and_dispatchable() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = harness_command_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "load commands").await?;
    wait_screen(&pty, "commands loaded", 8).await?;

    pty.write_str("/")?;
    let (_, models_row, _) = wait_popup_row(&pty, "models").await?;
    assert!(
        models_row.contains("main") && models_row.contains("<query>"),
        "harness models row lacks source badge or input hint: {models_row}"
    );
    assert!(
        models_row.contains("Search the harness model catalog"),
        "harness command description is clipped: {models_row}"
    );
    wait_popup_row(&pty, "help").await?;
    wait_popup_row(&pty, "latecmd").await?;
    clear_input(&pty, 1).await?;

    type_text(&pty, "/mod").await?;
    wait_popup_row(&pty, "/tiers").await?;
    let (_, models_row, _) = wait_popup_row(&pty, "models").await?;
    assert!(
        models_row.contains("/main:models") || models_row.contains("/models"),
        "fuzzy /mod query did not surface harness models: {models_row}"
    );
    assert!(
        models_row.contains("main"),
        "harness models row lacks its source badge: {models_row}"
    );
    clear_input(&pty, 4).await?;

    type_text(&pty, "/help").await?;
    let (index, row, rows) = wait_popup_row(&pty, "/main:help").await?;
    assert!(
        row.contains("Harness-native help"),
        "colliding harness help row is incomplete: {row}; rows {rows:?}"
    );
    for _ in 0..index {
        pty.write(DOWN)?;
        settle(80).await;
    }
    pty.write(ENTER)?;
    wait_screen(&pty, "echo(model-alpha): /help", 8).await?;

    type_line(&pty, "/main:clear now").await?;
    wait_screen(&pty, "echo(model-alpha): /clear now", 8).await?;
    type_line(&pty, "/compact deep").await?;
    wait_screen(&pty, "echo(model-alpha): /compact deep", 8).await?;

    exit_success(pty, "harness slash command TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
