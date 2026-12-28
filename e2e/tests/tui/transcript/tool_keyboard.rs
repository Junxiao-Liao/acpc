use super::support::*;
use serde_json::Value;

fn tool(id: &str, more: &Value) -> Step {
    let mut update = json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": id});
    if let (Some(update), Some(more)) = (update.as_object_mut(), more.as_object()) {
        update.extend(more.clone());
    }
    Step::Update { update }
}

fn printed(prefix: &str, count: usize) -> String {
    (1..=count).fold(String::new(), |text, line| {
        format!("{text}{prefix}_{line:02}\n")
    })
}

fn scenario_with_tools(world: &AcpcWorld, release: &Path) -> Scenario {
    let failed_output = format!(
        "{}error: BUILD_BROKE\n{}",
        printed("BEFORE", 9),
        printed("AFTER", 9)
    );
    let long_path = format!("src/{}the_end.rs", "a_folder_with_a_name/".repeat(9));
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("use tools".into()),
        ack: None,
        steps: vec![
            tool(
                "read",
                &json!({"title": "Read", "kind": "read", "status": "completed", "rawInput": {"path": long_path}}),
            ),
            tool(
                "pass",
                &json!({"kind": "execute", "status": "completed", "rawInput": {"command": "set -e\n\ncargo check\ncargo fmt"},
                    "rawOutput": {"output": printed("PASS", 60), "exitCode": 0}}),
            ),
            tool(
                "fail",
                &json!({"kind": "execute", "status": "completed", "rawInput": {"command": "cargo build"},
                    "rawOutput": {"output": failed_output, "exitCode": 101}}),
            ),
            tool(
                "live",
                &json!({"kind": "execute", "status": "in_progress", "rawInput": {"command": "cargo test"},
                    "content": [{"type": "content", "content": {"type": "text", "text": printed("LIVE", 9)}}]}),
            ),
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: Some(20_000),
            },
            Step::Update {
                update: json!({"sessionUpdate": "tool_call_update", "toolCallId": "live", "status": "completed"}),
            },
            text("all tools ended"),
            finish(),
        ],
    }];
    scenario
}

fn row_with(screen: &str, text: &str) -> String {
    let row = screen.lines().find(|line| line.contains(text));
    row.unwrap_or_else(|| panic!("{text:?} is missing:\n{screen}"))
        .trim()
        .to_owned()
}

#[tokio::test]
async fn tools_take_one_row_and_open_with_the_keyboard() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-live-tool");
    world.seed_fake_harness("main", &scenario_with_tools(&world, &release));
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "use tools").await?;
    wait_screen(&pty, "LIVE_09", 8).await?;

    let screen = pty.screen_text();
    let read = row_with(&screen, "✓ Read");
    assert!(read.ends_with("the_end.rs") && read.contains('…'), "{read}");
    assert_eq!(
        row_with(&screen, "cargo check"),
        "✓ $ cargo check …  60 lines"
    );
    assert_eq!(
        row_with(&screen, "cargo build"),
        "× $ cargo build  exit 101"
    );
    assert_eq!(
        row_with(&screen, "cargo test"),
        "● $ cargo test  running · 9 lines"
    );
    let tools: Vec<&str> = screen
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.contains("cargo build"))
        .take(9)
        .collect();
    assert_eq!(
        tools,
        [
            "× $ cargo build  exit 101",
            "│ error: BUILD_BROKE",
            "│ AFTER_01",
            "│ AFTER_02",
            "▸ +16 more lines",
            "● $ cargo test  running · 9 lines",
            "│ LIVE_07",
            "│ LIVE_08",
            "│ LIVE_09",
        ],
        "{screen}"
    );

    std::fs::write(&release, "release")?;
    wait_screen(&pty, "all tools ended", 8).await?;
    assert_screen(&pty, "✓ $ cargo test  9 lines");
    assert_screen_absent(&pty, "LIVE_09");

    pty.write(ALT_T)?;
    wait_screen(&pty, "▸ ✓ $ cargo test", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "▸ × $ cargo build", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "▸ ✓ $ cargo check", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "PASS_01", 4).await?;
    assert_screen(&pty, "▸ ✓ $ set -e");
    pty.write(END)?;
    wait_screen(&pty, "all tools ended", 4).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["▸ ✓ $ cargo test"], 4).await?;
    pty.write(ALT_T)?;
    wait_screen(&pty, "▸ ✓ $ cargo test", 4).await?;
    pty.write(HOME)?;
    wait_screen(&pty, "▸ ✓ Read", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "a_name/the_end.rs", 4).await?;
    pty.write_str("typed")?;
    wait_screen(&pty, "▸ typed", 4).await?;
    exit_success(pty, "tool keyboard TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_click_in_the_conversation_returns_to_the_input() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-live-tool");
    std::fs::write(&release, "release")?;
    world.seed_fake_harness("main", &scenario_with_tools(&world, &release));
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "use tools").await?;
    wait_screen(&pty, "all tools ended", 8).await?;
    pty.write(ALT_T)?;
    wait_screen(&pty, "▸ ✓ $ cargo test", 4).await?;
    let row = screen_row(&pty.screen_text(), "all tools ended")?;
    pty.write(&mouse_click(8, row))?;
    wait_screen_clear(&pty, &["▸ ✓ $ cargo test"], 4).await?;

    let row = screen_row(&pty.screen_text(), "cargo test")?;
    pty.write(&mouse_click(8, row))?;
    wait_screen(&pty, "LIVE_01", 4).await?;
    pty.write_str("typed after the click")?;
    wait_screen(&pty, "▸ typed after the click", 4).await?;
    exit_success(pty, "click in the conversation TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
