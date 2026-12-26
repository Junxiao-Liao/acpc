use super::support::*;

#[tokio::test]
async fn an_unknown_command_is_not_sent_to_the_agent() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/zzz now").await?;
    wait_screen(&pty, "No command /zzz · /main:zzz sends it to main", 5).await?;
    assert_screen(&pty, "▸ /zzz now");
    settle(500).await;
    assert_screen_absent(&pty, "echo(model-alpha)");

    for _ in 0.."/zzz now".len() {
        pty.write(b"\x7f")?;
    }
    type_line(&pty, "/tmp/notes.txt is a file").await?;
    wait_screen(&pty, "echo(model-alpha): /tmp/notes.txt is a file", 10).await?;
    exit_success(pty, "unknown command TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_command_of_the_harness_can_be_the_first_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    scenario.controls.available_commands = vec![json!({"name": "review", "description": "Review"})];
    scenario.controls.announce_commands_after_ms = Some(300);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/review the diff").await?;
    wait_screen(&pty, "echo(model-alpha): /review the diff", 10).await?;
    type_line(&pty, "/zzz now").await?;
    wait_screen(&pty, "No command /zzz · /main:zzz sends it to main", 5).await?;
    exit_success(pty, "command as first message TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_command_offers_the_values_it_takes() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/theme ")?;
    for theme in ["auto", "light", "dark", "high-contrast"] {
        wait_screen(&pty, theme, 5).await?;
    }
    assert_screen(&pty, "● /theme auto");
    pty.write_str("li")?;
    wait_screen_clear(&pty, &["high-contrast"], 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Theme: light", 5).await?;
    pty.write_str("/theme ")?;
    wait_screen(&pty, "● /theme light", 5).await?;
    assert_screen_absent(&pty, "● /theme auto");
    exit_success(pty, "command values TUI").await?;
    Ok(())
}

#[tokio::test]
async fn an_unfinished_message_survives_a_look_at_earlier_ones() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "first message").await?;
    wait_screen(&pty, "echo(model-alpha): first message", 10).await?;
    pty.write_str("half a thought")?;
    pty.write(UP)?;
    wait_screen(&pty, "▸ first message", 5).await?;
    pty.write(DOWN)?;
    wait_screen(&pty, "▸ half a thought", 5).await?;
    exit_success(pty, "draft and history TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
