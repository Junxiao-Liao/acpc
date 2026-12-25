use super::support::*;

pub async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
}

fn assert_redesigned_chrome(screen: &str) {
    for heading in ["Topology", "Tier Assignments", "Harness Defaults"] {
        assert!(
            screen.contains(heading),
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
        screen.contains("↑↓ move · ←→ change · Enter pick · Esc apply & close"),
        "redesigned /tiers footer missing:\n{screen}"
    );
}

async fn wait_default_effort(data_dir: &Path, expected: &str) -> anyhow::Result<()> {
    for _ in 0..40 {
        let value = first_string(
            data_dir,
            "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = ''",
        )
        .await?;
        if value.as_deref() == Some(expected) {
            return Ok(());
        }
        settle(75).await;
    }
    anyhow::bail!("default tier effort {expected:?} was not persisted")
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
        effort_row.contains("default") && effort_row.contains("step"),
        "default lead effort row is not steppable without an explicit model: {effort_row:?}"
    );
    pty.write(RIGHT)?;
    settle(180).await;
    let screen = pty.screen_text();
    let effort_row =
        acpc_e2e::tui_support::focused_row_text(&screen, "Effort").expect("focused effort row");
    assert!(
        effort_row.contains(" low") && !effort_row.contains("needs explicit model"),
        "effort did not step without an explicit model: {effort_row:?}\n{screen}"
    );

    pty.write(DOWN)?;
    settle(180).await;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let defaults_index = lines
        .iter()
        .position(|line| line.contains("Harness Defaults"))
        .expect("Harness Defaults heading");
    let focused_index = lines
        .iter()
        .position(|line| line.contains('▸') && line.contains("Model"))
        .expect("focused default model row");
    assert!(
        focused_index > defaults_index,
        "Down did not flow continuously from tier effort into Harness Defaults:\n{screen}"
    );
    let focused_row = lines[focused_index].to_owned();
    pty.write(TAB)?;
    settle(160).await;
    let screen_after_tab = pty.screen_text();
    assert!(
        screen_after_tab.contains(&focused_row),
        "Tab jumped sections inside /tiers instead of leaving single-axis navigation intact:\n{screen_after_tab}"
    );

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
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen(&pty, "Harness Defaults", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    settle(300).await;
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
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    settle(250).await;
    focus_row_down(&pty, "Harness", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● main", 4).await?;
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    settle(250).await;
    let screen = pty.screen_text();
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
    settle(120).await;
    pty.write(ENTER)?;
    settle(250).await;
    let screen = pty.screen_text();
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
    wait_screen(&pty, "3 client(s)", 5).await?;
    settle(300).await;
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(DOWN)?;
    settle(100).await;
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

#[tokio::test]
async fn the_delegation_row_says_what_the_lead_may_do() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "Coordinator", 5).await?;
    focus_row_down(&pty, "Delegation", 3).await?;
    wait_screen(&pty, "the lead can work directly or delegate", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(
        &pty,
        "the lead cannot edit files and must delegate changes",
        5,
    )
    .await?;
    exit_success(pty, "delegation caption TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
