use super::approval_modes::{
    ACCEPT_EDITS, BYPASS_PERMISSIONS, MANUAL, allow_the_update, mode_records, mode_scenario,
    permission_script, step_to_mode, wait_for_mode,
};
use super::support::*;
use acpc_e2e::db_fixtures as db;

fn mode_report(prompt: &str, mode: &str, answer: &str) -> PromptScript {
    PromptScript {
        expect_text: Some(prompt.into()),
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({"sessionUpdate": "current_mode_update", "currentModeId": mode}),
            },
            text(answer),
            finish(),
        ],
    }
}

async fn save_mode(world: &AcpcWorld, mode: &str) -> anyhow::Result<()> {
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = mode.into();
    store.save_settings(&settings).await?;
    Ok(())
}

async fn begin(pty: &PtySessionHandle, answer: &str) -> anyhow::Result<()> {
    wait_screen(pty, COMPOSER_BEFORE_A_SESSION, 10).await?;
    send_and_wait_for_the_end(pty, "begin", answer).await?;
    Ok(())
}

async fn close(pty: PtySessionHandle, world: &AcpcWorld) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn stepping_continues_from_a_mode_the_harness_entered_itself() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(
        &world,
        &[MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS],
        "manual",
    );
    scenario.prompts = vec![mode_report("begin", "acceptEdits", "the harness moved on")];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    begin(&pty, "the harness moved on").await?;
    wait_for_mode(&pty, "Allow Edits").await?;
    step_to_mode(&pty, "Bypass").await?;
    close(pty, &world).await?;
    assert_eq!(mode_records(&world), ["bypassPermissions"]);
    Ok(())
}

#[tokio::test]
async fn a_stricter_mode_entered_by_the_harness_is_enforced() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(
        &world,
        &[MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS],
        "bypassPermissions",
    );
    scenario.prompts = vec![
        mode_report("begin", "manual", "the harness became careful"),
        permission_script("ask me", "asked and answered"),
        mode_report("relax", "bypassPermissions", "the harness relaxed again"),
        permission_script("go ahead", "answered without asking"),
    ];
    scenario.repeat_last_prompt = false;
    world.seed_fake_harness("main", &scenario);
    save_mode(&world, "bypass").await?;
    let pty = spawn_tui(&world, &[], ROWS)?;
    begin(&pty, "the harness became careful").await?;
    wait_for_mode(&pty, "Manual").await?;
    pty.write_str("ask me\r")?;
    allow_the_update(&pty, "asked and answered").await?;
    send_and_wait_for_the_end(&pty, "relax", "the harness relaxed again").await?;
    wait_for_mode(&pty, "Bypass").await?;
    send_and_wait_for_the_end(&pty, "go ahead", "answered without asking").await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_looser_mode_entered_by_a_two_tier_lead_is_shown_but_not_adopted() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let modes = [MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS];
    let mut scenario = mode_scenario(&world, &modes, "manual");
    let options = modes.map(|(value, name)| json!({"value": value, "name": name}));
    let report = PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({
                    "sessionUpdate": "config_option_update",
                    "configOptions": [{
                        "configId": "mode",
                        "name": "Mode",
                        "category": "mode",
                        "type": "select",
                        "currentValue": "bypassPermissions",
                        "options": options,
                    }],
                }),
            },
            text("the harness relaxed"),
            finish(),
        ],
    };
    scenario.prompts = vec![report, permission_script("ask me", "asked and answered")];
    scenario.repeat_last_prompt = false;
    world.seed_fake_harness("main", &scenario);
    world.seed_fake_harness_as("worker", &base_scenario(&world), false);
    let pty = spawn_tui(
        &world,
        &["--worker", "worker", "--allow-automated-workers"],
        ROWS,
    )?;
    begin(&pty, "the harness relaxed").await?;
    wait_for_mode(&pty, "Bypass").await?;
    pty.write_str("ask me\r")?;
    allow_the_update(&pty, "asked and answered").await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_report_of_the_unchanged_harness_mode_keeps_the_client_policy() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(&world, &[("build", "Build"), ("plan", "Plan")], "build");
    scenario.prompts = vec![
        mode_report("begin", "build", "still building"),
        permission_script("go ahead", "answered without asking"),
    ];
    scenario.repeat_last_prompt = false;
    world.seed_fake_harness("main", &scenario);
    save_mode(&world, "bypass").await?;
    let pty = spawn_tui(&world, &[], ROWS)?;
    begin(&pty, "still building").await?;
    wait_for_mode(&pty, "Bypass").await?;
    send_and_wait_for_the_end(&pty, "go ahead", "answered without asking").await?;
    wait_for_mode(&pty, "Bypass").await?;
    close(pty, &world).await
}
