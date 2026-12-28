use crate::approvals::support::*;

#[tokio::test]
async fn every_screen_names_the_key_that_closes_it_in_a_narrow_window() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world, vec![script("go", vec![finish()])]);
    let pty = open(&world, NARROW, &[])?;
    for (command, title) in [
        ("/connect", "› Connect"),
        ("/tiers", "› Tiers"),
        ("/help", "› Help"),
        ("/resume", "Sessions"),
        ("/remote-control", "Remote control"),
    ] {
        send(&pty, command).await?;
        wait_screen(&pty, title, 5).await?;
        wait_screen(&pty, "Esc close", 5).await?;
        pty.write(ESC)?;
        wait_screen_clear(&pty, &["Esc close"], 5).await?;
    }
    exit_tui(&pty).await?;
    pty.wait_exit(10).await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn an_approval_is_announced_on_a_screen_that_covers_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let ask_file = world.path("ask");
    seed(
        &world,
        vec![script(
            "go",
            vec![
                text("first words"),
                Step::WaitFile {
                    path: ask_file.display().to_string(),
                    timeout_ms: Some(20_000),
                },
                Step::Permission(permission(
                    "one",
                    command_call("Change the notes", "update-notes"),
                    Some("deny"),
                )),
                finish(),
            ],
        )],
    );
    let pty = open(&world, NARROW, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, "first words", 10).await?;
    for (command, title) in [("/help", "› Help"), ("/resume", "Sessions")] {
        pty.write_str(command)?;
        pty.write(ENTER)?;
        wait_screen(&pty, title, 5).await?;
        std::fs::write(&ask_file, "")?;
        wait_screen(&pty, "Approval needed", 5).await?;
        assert_screen(&pty, title);
        assert_screen_absent(&pty, "$ update-notes");
        pty.write(ESC)?;
        wait_screen(&pty, "$ update-notes", 5).await?;
    }
    press(&pty, RIGHT).await?;
    press(&pty, RIGHT).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Denied", 5).await?;
    exit_tui(&pty).await?;
    pty.wait_exit(10).await?;
    world.assert_clean_fixture();
    Ok(())
}
