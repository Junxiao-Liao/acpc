use super::approval_modes::{
    ACCEPT_EDITS, BYPASS_PERMISSIONS, MANUAL, mode_records, mode_scenario, permission_script,
    wait_bottom_badge,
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

async fn send(pty: &PtySessionHandle, prompt: &str) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 10).await?;
    pty.write_str(&format!("{prompt}\r"))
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
    send(&pty, "begin").await?;
    wait_screen(&pty, "the harness moved on", 10).await?;
    wait_bottom_badge(&pty, "Allow Edits", 5).await?;
    wait_screen(&pty, COMPOSER, 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_bottom_badge(&pty, "Bypass", 5).await?;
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
    send(&pty, "begin").await?;
    wait_screen(&pty, "the harness became careful", 10).await?;
    wait_bottom_badge(&pty, "Manual", 5).await?;
    send(&pty, "ask me").await?;
    wait_screen(&pty, "Update notes", 8).await?;
    settle(350).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "asked and answered", 8).await?;
    send(&pty, "relax").await?;
    wait_screen(&pty, "the harness relaxed again", 8).await?;
    wait_bottom_badge(&pty, "Bypass", 5).await?;
    send(&pty, "go ahead").await?;
    wait_screen(&pty, "answered without asking", 8).await?;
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
    send(&pty, "begin").await?;
    wait_screen(&pty, "the harness relaxed", 10).await?;
    wait_bottom_badge(&pty, "Bypass", 5).await?;
    send(&pty, "ask me").await?;
    wait_screen(&pty, "Update notes", 8).await?;
    settle(350).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "asked and answered", 8).await?;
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
    send(&pty, "begin").await?;
    wait_screen(&pty, "still building", 10).await?;
    wait_screen(&pty, COMPOSER, 5).await?;
    settle(300).await;
    wait_bottom_badge(&pty, "Bypass", 5).await?;
    send(&pty, "go ahead").await?;
    wait_screen(&pty, "answered without asking", 8).await?;
    wait_bottom_badge(&pty, "Bypass", 5).await?;
    close(pty, &world).await
}
