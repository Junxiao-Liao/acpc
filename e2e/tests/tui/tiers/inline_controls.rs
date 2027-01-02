use crate::commands::support::*;

pub async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next() {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
}

fn assert_redesigned_chrome(screen: &str) {
    for heading in ["Lead", "Harness defaults"] {
        assert!(
            screen.lines().any(|line| line.trim() == heading),
            "missing /tiers heading {heading:?}:\n{screen}"
        );
    }
    for forbidden in [
        "Topology & Delegation",
        "Discard unsaved changes?",
        "needs explicit model",
        "(inherit)",
        "agent default",
        "[Save]",
    ] {
        assert!(
            !screen.contains(forbidden),
            "obsolete /tiers chrome {forbidden:?} rendered:\n{screen}"
        );
    }
    assert!(
        screen.contains("↑↓ move · ←→ change · Esc close"),
        "redesigned /tiers footer missing:\n{screen}"
    );
}

async fn wait_default_effort(data_dir: &Path, expected: &str) -> anyhow::Result<()> {
    wait_until(&format!("the saved default effort {expected:?}"), async || {
        let value = first_string(
            data_dir,
            "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = ''",
        )
        .await?;
        anyhow::ensure!(value.as_deref() == Some(expected), "{value:?}");
        Ok(())
    })
    .await
}

async fn press_in_focused_row(
    pty: &PtySessionHandle,
    key: &[u8],
    label: &str,
    value: &str,
) -> anyhow::Result<String> {
    let awaited = format!("{value:?} in the focused row {label:?}");
    press_and_wait_until(pty, key, &awaited, |screen| {
        let row = acpc_e2e::tui_support::focused_row_text(screen, label);
        row.is_some_and(|row| row.contains(value))
    })
    .await
}

fn model_write_count(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["kind"] == "set_config" && row["config"] == "model")
        .count()
}

async fn lower_default_effort_along_single_axis(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let harness_row = focus_row_down(pty, "Harness", 4).await?;
    assert!(
        harness_row.contains("main"),
        "lead harness row did not follow Mode through Down navigation: {harness_row:?}"
    );
    let model_row = focus_row_down(pty, "Model", 3).await?;
    assert!(
        model_row.contains("default"),
        "lead model row did not use the unified default label: {model_row:?}"
    );
    let effort_row = focus_row_down(pty, "Effort", 3).await?;
    assert!(
        effort_row.contains("default") && pty.screen_text().contains("←→ change"),
        "default lead effort row is not steppable without an explicit model: {effort_row:?}"
    );
    let screen = press_in_focused_row(pty, RIGHT, "Effort", "‹low›").await?;
    let effort_row =
        acpc_e2e::tui_support::focused_row_text(&screen, "Effort").expect("focused effort row");
    assert!(
        effort_row.contains("‹low›") && !effort_row.contains("needs explicit model"),
        "effort did not step without an explicit model: {effort_row:?}\n{screen}"
    );

    press_and_wait_for_marked_row(pty, DOWN).await?;
    let screen = pty.screen_text();
    let focused_row = screen
        .lines()
        .skip_while(|line| !line.contains("Harness defaults"))
        .find(|line| line.contains('▸'))
        .unwrap_or_else(|| {
            panic!("Down did not flow from tier effort into Harness defaults:\n{screen}")
        })
        .to_owned();
    assert!(
        focused_row.contains("default model"),
        "the first harness default is not focused: {focused_row:?}\n{screen}"
    );
    pty.write(TAB)?;
    wait_screen(pty, "Configured", 5).await?;
    wait_screen_clear(pty, &["Applying the tiers"], 5).await?;
    pty.write(b"\x1b[Z")?;
    wait_screen(pty, "Harness defaults", 5).await?;
    wait_screen(pty, "default model", 5).await?;

    Ok(())
}

#[tokio::test]
async fn tiers_single_axis_default_effort_and_auto_apply() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let records_file = world.path("config-records.jsonl");
    let mut scenario = pty_mock_scenario(&world);
    scenario.records_file = Some(records_file.display().to_string());
    scenario.record_config_options = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("warm up".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): warm up"), finish()],
        },
        PromptScript {
            expect_text: Some("effort probe".into()),
            ack: None,
            steps: vec![text("effort(low)"), finish()],
        },
    ];
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "warm up").await?;
    wait_screen(&pty, "echo(model-alpha): warm up", 8).await?;
    let baseline_model_writes = model_write_count(&records_file);

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen(&pty, "Harness defaults", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    wait_for_marked_row(&pty, "Mode").await?;
    let screen = pty.screen_text();
    assert_redesigned_chrome(&screen);
    assert!(
        !screen.contains("Save"),
        "explicit save chrome rendered:\n{screen}"
    );
    let mode_row =
        acpc_e2e::tui_support::focused_row_text(&screen, "Mode").expect("initial Mode row focus");
    assert!(
        mode_row.contains("1-tier"),
        "initial Mode row mismatch: {mode_row:?}\n{screen}"
    );

    lower_default_effort_along_single_axis(&pty).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 8).await?;
    assert_screen_absent(&pty, "Discard unsaved changes?");
    wait_default_effort(&world.data_dir, "low").await?;
    type_line(&pty, "effort probe").await?;
    wait_screen(&pty, "effort(low)", 8).await?;
    exit_success(pty, "tiers auto-apply TUI").await?;

    let records = std::fs::read_to_string(&records_file).unwrap_or_default();
    let rows: Vec<serde_json::Value> = records
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(
        rows.iter().any(|row| {
            row["kind"] == "set_config" && row["config"] == "effort" && row["value"] == "low"
        }),
        "auto-apply did not send low default effort to the live session: {rows:?}"
    );
    assert_eq!(
        model_write_count(&records_file),
        baseline_model_writes,
        "default-effort application selected an explicit model: {rows:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn tiers_harness_dropdown_roundtrip_and_connect_activation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("warm up".into()),
        ack: None,
        steps: vec![text("echo(model-alpha): warm up"), finish()],
    }];
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "warm up").await?;
    wait_screen(&pty, "echo(model-alpha): warm up", 8).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Harness", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● main", 4).await?;
    pty.write(DOWN)?;
    let screen = press_in_focused_row(&pty, ENTER, "Harness", "worker").await?;
    let harness_row = acpc_e2e::tui_support::focused_row_text(&screen, "Harness")
        .expect("focused harness row after dropdown pick");
    assert!(
        harness_row.contains("worker"),
        "dropdown pick did not retarget the tier harness: {harness_row:?}\n{screen}"
    );
    assert!(
        !screen.contains("[Save]") && !screen.contains("Discard unsaved changes?"),
        "obsolete save chrome rendered while editing harnesses:\n{screen}"
    );

    pty.write(ENTER)?;
    wait_screen(&pty, "● worker", 4).await?;
    pty.write(UP)?;
    let screen = press_in_focused_row(&pty, ENTER, "Harness", "main").await?;
    let harness_row = acpc_e2e::tui_support::focused_row_text(&screen, "Harness")
        .expect("focused harness row after roundtrip");
    assert!(
        harness_row.contains("main"),
        "roundtrip did not restore main: {harness_row:?}\n{screen}"
    );
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 6).await?;
    assert_screen_absent(&pty, "Discard unsaved changes?");

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen(&pty, "Configured (3)", 5).await?;
    focus_row_down(&pty, "lead", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● lead", 6).await?;
    wait_screen(&pty, "Switched to lead", 8).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, COMPOSER, 5).await?;
    exit_success(pty, "tiers dropdown/connect TUI").await?;

    let lead = first_string(
        &world.data_dir,
        "SELECT lead_harness_id FROM local_settings LIMIT 1",
    )
    .await?;
    assert_eq!(
        lead.as_deref(),
        Some("lead"),
        "connect activation did not persist lead harness"
    );
    world.assert_clean_fixture();
    Ok(())
}
