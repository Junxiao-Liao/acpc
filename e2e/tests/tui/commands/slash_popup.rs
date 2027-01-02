use super::support::*;

const LONG_DESCRIPTION: &str = "Explains every setting of the harness in detail, from the first start over models, tools, rules and skills to the limits of a plan, and helps to choose between them when several would do the same thing in a different way.";

fn scenario_with_commands(world: &AcpcWorld) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.controls.available_commands = vec![
        json!({"name": "goal", "description": "Work until it is done"}),
        json!({"name": "guide", "description": LONG_DESCRIPTION}),
        json!({"name": "usage", "description": "Show the usage"}),
    ];
    scenario
}

fn popup_height(screen: &str) -> Option<usize> {
    let row_of = |needle: &str| screen.lines().position(|line| line.contains(needle));
    Some(row_of("╰")? - row_of("╭ Commands")?)
}

#[tokio::test]
async fn harness_commands_show_before_the_first_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &scenario_with_commands(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write_str("/")?;
    wait_screen(&pty, "/goal", 10).await?;
    assert_screen(&pty, "/connect");
    assert_screen(&pty, "/help");
    clear_composer(&pty, "/").await?;
    exit_success(pty, "commands before the first message TUI").await?;
    let listed = world.run(&["sessions"], 15).await;
    assert_eq!(
        listed.stdout.trim(),
        "No sessions yet",
        "a session without a message was kept: {}",
        listed.stdout
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_closed_command_list_opens_again_with_the_next_slash() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &scenario_with_commands(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write_str("/")?;
    wait_screen(&pty, "/goal", 10).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["/goal"], 5).await?;
    clear_composer(&pty, "/").await?;
    pty.write_str("/")?;
    wait_screen(&pty, "/goal", 5).await?;
    exit_success(pty, "reopened command list TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn the_command_list_keeps_its_height_while_moving() -> anyhow::Result<()> {
    for (cols, rows) in [(110, 32), (60, 20)] {
        let world = AcpcWorld::new();
        seed_python_trio(&world, &scenario_with_commands(&world))?;
        let pty = spawn_sized_tui(&world, cols, rows)?;
        wait_screen(&pty, "Type a message", 10).await?;
        pty.write_str("/usage")?;
        wait_screen(&pty, "Show the usage", 10).await?;
        clear_composer(&pty, "/usage").await?;
        pty.write_str("/")?;
        wait_for_marked_row(&pty, "/connect").await?;
        let first = pty.screen_text();
        let height = popup_height(&first);
        assert!(height.is_some(), "no command list:\n{first}");
        for step in 0..18 {
            press_and_wait_for_marked_row(&pty, DOWN).await?;
            let screen = pty.screen_text();
            assert_eq!(
                popup_height(&screen),
                height,
                "the height changed at step {step}:\n{screen}"
            );
        }
        wait_screen(&pty, "▸ /usage", 5).await?;
        assert_screen(&pty, "─ main commands ─");
        exit_success(pty, "command list height TUI").await?;
        world.assert_clean_fixture();
    }
    Ok(())
}

#[tokio::test]
async fn a_session_started_for_its_commands_makes_way_for_other_tiers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &scenario_with_commands(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write_str("/")?;
    wait_screen(&pty, "/goal", 10).await?;
    pty.write_str("tiers\r")?;
    wait_screen(&pty, "Lead", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    exit_success(pty, "tiers after the command list TUI").await?;
    let listed = world.run(&["sessions"], 15).await;
    assert_eq!(listed.stdout.trim(), "No sessions yet", "{}", listed.stdout);
    world.assert_clean_fixture();
    Ok(())
}
