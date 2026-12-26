use super::support::*;

async fn render_markdown_and_copy_transcript_row(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "hello a4").await?;
    wait_screen(pty, "echo(model-alpha): hello a4", 8).await?;
    type_line(pty, "markdown test").await?;
    wait_screen(pty, "fn main() {}", 8).await?;
    for marker in [
        "Title",
        "• item with bold and code",
        "Name  │ Count",
        "alpha │    12",
        "[copy]",
    ] {
        assert_screen(pty, marker);
    }

    let echo_row = screen_row(&pty.screen_text(), "echo(model-alpha): hello a4")
        .expect("echo row before transcript drag");
    pty.write(&mouse_drag(4, 24, echo_row))?;
    wait_screen(pty, "Copied 20 characters", 5).await?;

    Ok(())
}

fn lead_effort_row(screen: &str) -> &str {
    screen
        .lines()
        .find(|line| line.contains("Effort") && !line.to_lowercase().contains("model"))
        .unwrap_or_default()
}

async fn wait_for_saved_effort(pty: &PtySessionHandle) -> String {
    for _ in 0..50 {
        settle(100).await;
        let screen = pty.screen_text();
        if !lead_effort_row(&screen).contains("default") {
            return screen;
        }
    }
    pty.screen_text()
}

async fn assert_alt_effort_shortcuts_are_unbound(pty: &PtySessionHandle) -> anyhow::Result<()> {
    for _ in 0..2 {
        pty.write(b"\x1b.")?;
        settle(150).await;
        pty.write(b"\x1b,")?;
        settle(150).await;
    }
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TIERS_SCREEN, 5).await?;
    let screen = wait_for_saved_effort(pty).await;
    let effort_row = lead_effort_row(&screen);
    assert!(
        effort_row.contains(" low")
            && !effort_row.contains("medium")
            && !effort_row.contains("high"),
        "unbound Alt effort shortcuts changed the draft effort row {effort_row:?}; screen:\n{screen}"
    );
    close_overlay_with_esc(pty, TIERS_SCREEN).await?;
    Ok(())
}

async fn exercise_initial_transcript_and_tiers(pty: &PtySessionHandle) -> anyhow::Result<()> {
    render_markdown_and_copy_transcript_row(pty).await?;
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TIERS_SCREEN, 5).await?;
    settle(500).await;
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    wait_screen(pty, "Lead model · ", 5).await?;
    pty.write(DOWN)?;
    wait_screen(pty, "● default", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, "● Low", 3).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, "● Medium", 3).await?;
    pty.write(LEFT)?;
    wait_screen(pty, "● Low", 3).await?;
    pty.write(ENTER)?;
    settle(400).await;
    assert_screen(pty, "model-alpha");
    assert_screen_absent(pty, "[Save]");
    pty.write(ESC)?;
    wait_screen(pty, COMPOSER, 8).await?;
    assert_screen_absent(pty, "Discard unsaved changes?");

    assert_alt_effort_shortcuts_are_unbound(pty).await?;
    Ok(())
}

async fn exercise_themes_and_connect_tabs(pty: &PtySessionHandle) -> anyhow::Result<()> {
    for (argument, label) in [
        ("16-color", "16-color"),
        ("high-contrast", "high-contrast"),
        ("dark", "dark"),
        ("light", "light"),
    ] {
        type_line(pty, &format!("/theme {argument}")).await?;
        wait_screen(pty, &format!("Theme: {label}"), 4).await?;
    }

    type_line(pty, "/connect").await?;
    wait_screen(pty, "● Configured", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, "● ACP Registry", 4).await?;
    pty.write(LEFT)?;
    wait_screen(pty, "● Configured", 4).await?;
    close_overlay_with_esc(pty, "Configured").await?;

    Ok(())
}

async fn round_trip_topology_change(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TIERS_SCREEN, 5).await?;
    settle(250).await;
    for _ in 0..12 {
        pty.write(UP)?;
    }
    settle(150).await;
    pty.write(RIGHT)?;
    settle(250).await;
    assert_screen(pty, "Delegation");
    assert_screen(pty, "Optional");
    assert_screen(pty, "Required");
    assert_screen_absent(pty, "[Save]");
    assert_screen_absent(pty, "Discard unsaved changes?");
    pty.write(LEFT)?;
    settle(180).await;
    pty.write(ESC)?;
    wait_screen(pty, COMPOSER, 5).await?;
    assert_screen_absent(pty, "Discard unsaved changes?");
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TIERS_SCREEN, 5).await?;
    settle(400).await;
    assert!(
        !pty.screen_text()
            .lines()
            .any(|line| line.trim() == "Worker"),
        "round-tripped topology change left the worker tier visible:\n{}",
        pty.screen_text()
    );
    close_overlay_with_esc(pty, TIERS_SCREEN).await?;

    Ok(())
}

async fn assert_help_and_status_bar_omit_removed_shortcuts(
    pty: &PtySessionHandle,
) -> anyhow::Result<()> {
    pty.write(&mouse_click(COLS - 4, ROWS))?;
    wait_screen(pty, "Esc close", 5).await?;
    let mut downs = Vec::new();
    for _ in 0..20 {
        downs.extend_from_slice(DOWN);
    }
    pty.write(&downs)?;
    wait_screen(pty, "Ctrl+C", 5).await?;
    assert_screen_absent(pty, "Alt+,");
    assert_screen_absent(pty, "Alt+.");
    assert_screen_absent(pty, "Ctrl+S");
    pty.write(ESC)?;
    wait_screen_clear(pty, &["Esc close"], 5).await?;
    wait_screen(pty, COMPOSER, 5).await?;
    let first_line = pty
        .screen_text()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    assert!(
        !first_line.to_lowercase().contains("copy"),
        "copy-mode text visible in status bar: {first_line:?}\n{}",
        pty.screen_text()
    );
    assert_screen_absent(pty, "copy:on");
    wait_screen_clear(pty, &["Theme: light"], 10).await?;
    let before_ctrl_s = pty.screen_text();
    pty.write(b"\x13")?;
    settle(500).await;
    assert_eq!(
        pty.screen_text(),
        before_ctrl_s,
        "unbound Ctrl+S changed the rendered screen"
    );
    Ok(())
}

async fn exercise_theme_connect_topology_and_copy_mode(
    pty: &PtySessionHandle,
) -> anyhow::Result<()> {
    exercise_themes_and_connect_tabs(pty).await?;
    round_trip_topology_change(pty).await?;
    assert_help_and_status_bar_omit_removed_shortcuts(pty).await?;
    Ok(())
}

async fn assert_persisted_settings(world: &AcpcWorld) -> anyhow::Result<()> {
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT theme FROM local_settings WHERE id = 1"
        )
        .await?,
        Some("light".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT model_id FROM tier_model_preferences WHERE tier = 'lead' AND harness_id = 'main'",
        )
        .await?,
        Some("model-alpha".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'",
        )
        .await?,
        Some("low".to_owned())
    );
    Ok(())
}

async fn verify_reopened_effort(world: &AcpcWorld, records_file: &Path) -> anyhow::Result<()> {
    let mut reopened_scenario = pty_mock_scenario(&world.fixture_log);
    reopened_scenario.records_file = Some(records_file.display().to_string());
    reopened_scenario.record_config_options = true;
    reopened_scenario.prompts = vec![PromptScript {
        expect_text: Some("effort probe".into()),
        ack: None,
        steps: vec![text("effort(low)"), finish()],
    }];
    world.write_harness_scenario("main", &reopened_scenario);
    let reopened = spawn_tui(world, ROWS)?;
    wait_screen(&reopened, COMPOSER_OFFLINE, 10).await?;
    type_line(&reopened, "effort probe").await?;
    wait_screen(&reopened, "effort(low)", 8).await?;
    let reopen_screen = reopened.screen_text();
    let header = reopen_screen.lines().next().unwrap_or_default();
    assert!(
        header.contains("main/model-alpha/low"),
        "harness, model and effort are missing in the header: {header:?}\n{reopen_screen}"
    );
    let bottom = reopen_screen.lines().last().unwrap_or_default();
    assert!(
        !bottom.contains("model-alpha") && !bottom.contains('·') && !bottom.contains("[offline]"),
        "bottom bar retained legacy separators or offline noise: {bottom:?}"
    );
    let reopen_outcome = exit_success(reopened, "persisted-theme reopen").await?;
    let reopen_raw = String::from_utf8_lossy(&reopen_outcome.output);
    assert!(
        reopen_raw.contains("48;2;248;246;239"),
        "persisted light theme was not active on first repaint"
    );
    let records = std::fs::read_to_string(records_file).unwrap_or_default();
    let restored_effort = records
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .any(|row| {
            row.get("kind").and_then(serde_json::Value::as_str) == Some("set_config")
                && row.get("config").and_then(serde_json::Value::as_str) == Some("effort")
                && row.get("value").and_then(serde_json::Value::as_str) == Some("low")
        });
    assert!(
        restored_effort,
        "reopened session did not apply the persisted low effort; records:\n{records}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn keyboard_effort_theme_mouse() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let records_file = world.workspace.join("config-records.jsonl");
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.records_file = Some(records_file.display().to_string());
    scenario.record_config_options = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("hello a4".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
        },
        PromptScript {
            expect_text: Some("markdown test".into()),
            ack: None,
            steps: vec![text(MARKDOWN_REPLY), finish()],
        },
    ];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    exercise_initial_transcript_and_tiers(&pty).await?;
    exercise_theme_connect_topology_and_copy_mode(&pty).await?;

    let outcome = exit_success(pty, "keyboard/theme/mouse TUI").await?;
    let raw = String::from_utf8_lossy(&outcome.output);
    for sequence in ["48;2;20;27;25", "48;2;248;246;239"] {
        assert!(
            raw.contains(sequence),
            "missing exact theme color {sequence} in raw terminal output"
        );
    }
    let loading_at = raw.find("Loading ").unwrap_or(usize::MAX);
    let configured_at = raw.find("● Configured (").unwrap_or(usize::MAX);
    assert!(
        loading_at < usize::MAX && configured_at > loading_at,
        "connect did not render its loading state before the loaded catalog"
    );

    assert_persisted_settings(&world).await?;
    verify_reopened_effort(&world, &records_file).await?;
    Ok(())
}
