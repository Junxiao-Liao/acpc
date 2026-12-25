use super::support::*;

#[tokio::test]
async fn answers_leave_a_line_that_is_still_there_after_a_resume() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let ask = |id: &str, command: &str, option: &str| {
        Step::Permission(permission(
            id,
            command_call("Change the notes", command),
            Some(option),
        ))
    };
    seed(
        &world,
        vec![script(
            "go",
            vec![
                ask("one", "update-notes write alpha", "global"),
                ask("two", "update-notes write beta", "global"),
                ask("three", "wipe-notes gamma", "deny"),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, WIDE, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, "Always: update-notes write …", 10).await?;
    press(&pty, RIGHT).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "$ wipe-notes gamma", 8).await?;
    press(&pty, RIGHT).await?;
    pty.write(RIGHT)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answered", 8).await?;
    let records = [
        "Always allowed · Change the notes · update-notes write alpha",
        "Denied · Change the notes · wipe-notes gamma",
    ];
    for record in records {
        assert_screen(&pty, record);
    }
    assert_screen_absent(&pty, "update-notes write beta");
    exit_tui(&pty).await?;
    pty.wait_exit(10).await?;

    seed_resumed(&world);
    let reopened = open(&world, WIDE, &["--continue"])?;
    for record in records {
        wait_screen(&reopened, record, 10).await?;
    }
    assert_screen_absent(&reopened, "update-notes write beta");
    exit_tui(&reopened).await?;
    reopened.wait_exit(10).await?;
    world.assert_clean_fixture();
    Ok(())
}
