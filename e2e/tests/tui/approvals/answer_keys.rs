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
    assert_screen(&pty, "$ rm -rf build");
    assert_screen(&pty, "waiting for you");
    assert_screen_absent(&pty, "working");
    assert_screen_absent(&pty, "answered");

    pty.write(ESC)?;
    wait_screen(&pty, "Esc Cancel", 5).await?;
    pty.write_str("s")?;
    wait_screen(&pty, "Esc answer", 5).await?;
    assert_screen(&pty, &format!("{DRAFT}s"));
    assert_screen(&pty, "waiting for you");
    assert_screen_absent(&pty, "answered");

    pty.write(ESC)?;
    wait_screen(&pty, "Esc Cancel", 5).await?;
    press(&pty, ENTER).await?;
    wait_screen(&pty, "answered", 8).await?;
    assert_screen(&pty, &format!("{DRAFT}s"));
    assert_screen_absent(&pty, "Approval needed");
    close(pty, &world).await
}

#[tokio::test]
async fn a_key_that_is_held_down_never_answers() -> anyhow::Result<()> {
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
    hold_key_until_seen_repeatedly(&pty, ENTER, LAST_BUTTON).await?;
    assert_screen_absent(&pty, "answered");
    press(&pty, ENTER).await?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}

#[tokio::test]
async fn questions_show_that_a_request_waits_behind_them() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let may_finish = world.workspace.join("may-finish");
    let request = PermissionStep {
        no_wait: true,
        ..permission("clean", command_call("Clean up", "rm -rf build"), None)
    };
    let question = ElicitStep {
        id: "question".into(),
        mode: "form".into(),
        message: "About the build".into(),
        requested_schema: Some(json!({
            "type": "object",
            "required": ["answer"],
            "properties": {
                "answer": {"type": "string", "title": "Keep it?", "enum": ["keep", "remove"]},
            },
        })),
        expect_action: Some("accept".into()),
        expect_content: Some(json!({"answer": "remove"})),
        ..ElicitStep::default()
    };
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(request),
                Step::Elicit(question),
                text("question answered"),
                Step::WaitFile {
                    path: may_finish.display().to_string(),
                    timeout_ms: Some(30_000),
                },
                text("all done"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, NARROW, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, "1 to approve · Ctrl+F hide", 10).await?;
    press(&pty, DOWN).await?;
    wait_screen(&pty, "▸ 2   remove", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "question answered", 8).await?;
    wait_screen(&pty, "$ rm -rf build", 5).await?;
    press(&pty, ENTER).await?;
    wait_screen(&pty, "Allowed once · Clean up", 5).await?;
    std::fs::write(&may_finish, "")?;
    wait_screen(&pty, "all done", 8).await?;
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
