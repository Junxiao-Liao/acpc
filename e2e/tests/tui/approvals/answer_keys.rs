use super::support::*;

const DRAFT: &str = "yes, and never always";

#[tokio::test]
async fn typing_fills_the_message_and_never_answers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(permission(
                    "clean",
                    command_call("Remove the build directory", "rm -rf build"),
                    Some("once"),
                )),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, WIDE, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, "Esc Cancel", 10).await?;
    pty.write_str(DRAFT)?;
    wait_screen(&pty, DRAFT, 5).await?;
    wait_screen(&pty, "Esc answer", 5).await?;
    settle(400).await;
    assert_screen(&pty, "$ rm -rf build");
    assert_screen_absent(&pty, "answered");

    pty.write(ESC)?;
    wait_screen(&pty, "Esc Cancel", 5).await?;
    pty.write_str("s")?;
    wait_screen(&pty, "Esc answer", 5).await?;
    assert_screen(&pty, &format!("{DRAFT}s"));

    pty.write(ESC)?;
    wait_screen(&pty, "Esc Cancel", 5).await?;
    press(&pty, ENTER).await?;
    wait_screen(&pty, "answered", 8).await?;
    assert_screen(&pty, &format!("{DRAFT}s"));
    assert_screen_absent(&pty, "Approval needed");
    close(pty, &world).await
}

#[tokio::test]
async fn a_second_request_keeps_the_chosen_answer_of_the_first() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let second_may_come = world.workspace.join("second-may-come");
    let first = PermissionStep {
        no_wait: true,
        ..permission("first", command_call("First command", "rm first"), None)
    };
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(first),
                Step::WaitFile {
                    path: second_may_come.display().to_string(),
                    timeout_ms: Some(20_000),
                },
                Step::Permission(permission(
                    "second",
                    command_call("Second command", "rm second"),
                    Some("once"),
                )),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, WIDE, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, "First command", 10).await?;
    press(&pty, RIGHT).await?;
    pty.write(RIGHT)?;
    std::fs::write(&second_may_come, "")?;
    wait_screen(&pty, "Approval needed · Lead · main · 1 of 2", 8).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Denied · First command · rm first", 8).await?;
    wait_screen(&pty, "$ rm second", 8).await?;
    press(&pty, ENTER).await?;
    wait_screen(&pty, "Allowed once · Second command · rm second", 8).await?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}
