use super::support::*;

#[cfg(unix)]
fn long_answers(world: &AcpcWorld) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.prompts = vec![PromptScript {
        steps: vec![
            Step::TextUntilFile {
                text: "word ".into(),
                path: world.path("profiled-{{prompt_text}}").display().to_string(),
            },
            text("\n\necho: {{prompt_text}}"),
            finish(),
        ],
        ..echo_prompt_script()
    }];
    scenario
}

#[cfg(unix)]
#[tokio::test]
async fn a_profile_is_taken_while_the_agent_answers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &long_answers(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    for refused in ["/profile 0", "/profile 301", "/profile soon"] {
        type_line(&pty, refused).await?;
        wait_screen(&pty, "Usage: /profile [1-300 seconds]", 5).await?;
        assert_screen(&pty, refused);
        clear_composer(&pty, refused).await?;
    }
    for turn in ["first", "second"] {
        type_line(&pty, "/profile 3").await?;
        wait_screen(&pty, "Recording a CPU profile for 3s", 5).await?;
        type_line(&pty, turn).await?;
        wait_screen(&pty, "CPU profile saved in", 20).await?;
        std::fs::write(world.path(&format!("profiled-{turn}")), "")?;
        wait_screen(&pty, &format!("echo: {turn}"), 10).await?;
    }
    let log =
        acpc_e2e::db_fixtures::connect_to(&acpc_e2e::db_fixtures::log_database(&world.data_dir))
            .await?;
    let stored = log
        .query("SELECT samples, stacks FROM cpu_profiles", ())
        .await?
        .map(|row| Ok((row.get::<i64>(0)?, row.get::<String>(1)?)))
        .collect::<anyhow::Result<Vec<_>>>()?;
    assert_eq!(stored.len(), 2, "{stored:?}");
    for (samples, stacks) in &stored {
        assert!(*samples > 0 && stacks.contains(";acpc"), "{stored:?}");
    }
    type_line(&pty, "/profile").await?;
    wait_screen(&pty, "Recording a CPU profile for 30s", 5).await?;
    type_line(&pty, "/profile").await?;
    wait_screen(&pty, "A CPU profile is already running", 5).await?;
    exit_tui(&pty).await?;
    let ended = pty.wait_exit(20).await?;
    assert!(ended.status.success(), "{:?}", ended.status);
    assert!(
        ended.screen.contains("CPU profile saved in"),
        "nothing is said about the unfinished profile: {}",
        ended.screen
    );
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn a_profile_needs_another_system() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/profile").await?;
    wait_screen(&pty, "CPU profiles need Linux or macOS", 5).await?;
    exit_success(pty, "after a refused profile").await?;
    Ok(())
}
