use super::support::*;

pub async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
}

pub fn field_row(screen: &str, label: &str, hint: &str) -> String {
    screen
        .lines()
        .find(|line| line.contains(label) && line.contains(hint))
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn tiers_inline_controls() -> anyhow::Result<()> {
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

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen(&pty, "Harness Defaults", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    settle(300).await;
    pty.write(TAB)?;
    settle(250).await;
    pty.write(ENTER)?;
    settle(400).await;
    assert_screen(&pty, "● main");
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    settle(300).await;
    let screen = pty.screen_text();
    let harness_row = field_row(&screen, "Harness", "Enter pick");
    assert!(
        harness_row.contains("worker"),
        "dropdown pick did not retarget the tier harness: {harness_row:?}\n{screen}"
    );
    assert!(
        screen.contains("unsaved changes"),
        "dirty badge missing after harness pick:\n{screen}"
    );
    pty.write(ENTER)?;
    settle(300).await;
    pty.write(UP)?;
    settle(100).await;
    pty.write(ENTER)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("unsaved changes"),
        "reselecting the original harness should restore the clean draft:\n{screen}"
    );
    let harness_row = field_row(&screen, "Harness", "Enter pick");
    assert!(
        harness_row.contains("main"),
        "roundtrip did not restore main: {harness_row:?}\n{screen}"
    );

    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Tier Model", 3).await?;
    wait_screen(&pty, "Alpha Fast", 4).await?;
    pty.write(DOWN)?;
    wait_screen_clear(&pty, &["Probing 'main'", "Loading models"], 6).await?;
    pty.write(ENTER)?;
    settle(400).await;
    assert_screen(&pty, "unsaved changes");
    pty.write(DOWN)?;
    settle(150).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        !effort_row.is_empty() && !effort_row.contains("inherit") && effort_row.contains(" low"),
        "effort row did not adopt the picker effort: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("inherit"),
        "cyclic inline effort stepping did not move from low to inherit: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("high"),
        "cyclic inline effort stepping did not move from inherit to high: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("medium"),
        "cyclic inline effort stepping did not move from high to medium: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains(" low") && !effort_row.contains("medium"),
        "cyclic inline effort stepping did not return to low: {effort_row:?}\n{screen}"
    );
    pty.write(TAB)?;
    settle(150).await;
    pty.write(TAB)?;
    settle(150).await;
    for _ in 0..3 {
        pty.write(UP)?;
        settle(80).await;
    }
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER, 6).await?;
    type_line(&pty, "effort probe").await?;
    wait_screen(&pty, "effort(low)", 8).await?;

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
    pty.write(ESC)?;
    settle(300).await;
    pty.write(ESC)?;
    wait_screen(&pty, "lead/", 8).await?;
    exit_success(pty, "tiers inline controls TUI").await?;

    let effort = first_string(
        &world.data_dir,
        "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'",
    )
    .await?;
    anyhow::ensure!(
        effort.as_deref() == Some("low"),
        "inline effort was not persisted: {effort:?}"
    );
    let lead = first_string(
        &world.data_dir,
        "SELECT lead_harness_id FROM local_settings LIMIT 1",
    )
    .await?;
    anyhow::ensure!(
        lead.as_deref() == Some("lead"),
        "connect activation did not persist lead harness: {lead:?}"
    );
    let records = std::fs::read_to_string(&records_file).unwrap_or_default();
    let applied_effort = records
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .any(|row| {
            row.get("kind").and_then(serde_json::Value::as_str) == Some("set_config")
                && row.get("config").and_then(serde_json::Value::as_str) == Some("effort")
                && row.get("value").and_then(serde_json::Value::as_str) == Some("low")
        });
    anyhow::ensure!(
        applied_effort,
        "Save & Apply did not send the low effort to the live session; records:\n{records}"
    );
    world.assert_clean_fixture();
    Ok(())
}
