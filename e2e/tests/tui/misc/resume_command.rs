use crate::history::support::*;

#[tokio::test]
async fn leaving_prints_the_command_that_opens_the_session_again() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("remember this\r")?;
    wait_screen(&pty, "echo(model-alpha): remember this", 10).await?;
    exit_tui(&pty).await?;
    wait_screen(&pty, "Continue with: acpc resume ", 10).await?;
    let screen = pty.screen_text();
    assert!(pty.wait_exit(10).await?.status.success(), "{screen}");
    let listed = world.run(&["sessions"], 15).await;
    let id = listed.stdout.split('\t').next().unwrap_or_default();
    assert!(
        screen.contains(&format!("acpc resume {id}")),
        "{screen}\n{}",
        listed.stdout
    );

    world.seed_fake_harness("main", &resume_scenario(&world));
    for name in [id, &id[..8]] {
        let again = spawn_tui(&world, &["resume", name])?;
        wait_screen(&again, "echo(model-alpha): remember this", 10).await?;
        exit_tui(&again).await?;
        wait_screen(&again, &format!("Continue with: acpc resume {id}"), 10).await?;
        assert!(again.wait_exit(10).await?.status.success());
    }
    Ok(())
}

#[tokio::test]
async fn leaving_without_a_message_names_no_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    exit_tui(&pty).await?;
    let left = pty.wait_exit(10).await?;
    assert!(left.status.success(), "{}", left.screen);
    assert!(!left.screen.contains("acpc resume"), "{}", left.screen);
    Ok(())
}

#[tokio::test]
async fn resuming_without_a_name_offers_the_list() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let pty = spawn_tui(&world, &["resume"])?;
    wait_screen(&pty, "+ New session", 10).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["+ New session"], 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
