use super::support::*;

fn assert_order(screen: &str, first: &str, second: &str) {
    let first_at = screen.find(first).expect("first text on the screen");
    let second_at = screen.find(second).expect("second text on the screen");
    assert!(
        first_at < second_at,
        "{first:?} is not above {second:?}:\n{screen}"
    );
}

#[tokio::test]
async fn a_narrow_card_shows_the_command_that_will_run() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let command = "rm -rf target/debug/incremental --one-file-system --verbose";
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(permission(
                    "clean",
                    command_call("Remove the build directory", command),
                    Some("deny"),
                )),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, NARROW, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, LAST_BUTTON, 10).await?;
    for shown in [
        "Approval needed · Lead · main",
        "Remove the build directory",
        "$ rm -rf target/debug/incremental --one-file-system",
        "--verbose",
        "Always: rm …",
        "Allow once",
    ] {
        assert_screen(&pty, shown);
    }
    assert_order(&pty.screen_text(), "$ rm -rf", LAST_BUTTON);
    press(&pty, RIGHT).await?;
    pty.write(RIGHT)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_card_names_each_file_and_what_happens_to_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let change = |path: &str, text: &str| json!({"type": "diff", "path": path, "newText": text});
    let deletion = json!({
        "toolCallId": "delete",
        "kind": "delete",
        "title": "Tidy up a.txt",
        "locations": [{"path": "a.txt"}],
    });
    let edits = json!({
        "toolCallId": "edits",
        "kind": "edit",
        "title": "Edit a.txt and b.txt",
        "content": [change("a.txt", "first\n"), change("b.txt", "second\n")],
    });
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(permission("delete", deletion, Some("once"))),
                Step::Permission(permission("edits", edits, Some("once"))),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, NARROW, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, LAST_BUTTON, 10).await?;
    assert_screen(&pty, "Tidy up a.txt");
    assert_screen(&pty, "delete a.txt");
    press(&pty, ENTER).await?;
    wait_screen(&pty, "Edit a.txt and b.txt", 8).await?;
    let screen = pty.screen_text();
    for (above, below) in [
        (" a.txt ", "+first"),
        ("+first", " b.txt "),
        (" b.txt ", "+second"),
    ] {
        let card = screen
            .split_once("Edit a.txt and b.txt")
            .map(|(_, card)| card);
        assert_order(card.expect("card"), above, below);
    }
    press(&pty, ENTER).await?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_long_explanation_of_always_leaves_room_for_the_command() -> anyhow::Result<()> {
    for size in [NARROW, (40, 12)] {
        see_the_command_beside_a_long_explanation(size).await?;
    }
    Ok(())
}

async fn see_the_command_beside_a_long_explanation(size: (u16, u16)) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let command = "cargo test --package command-line --features everything";
    let always = "and all other commands of the same kind in this folder ".repeat(12);
    let options = standard_permission_options()
        .into_iter()
        .map(|option| PermissionOptionSpec {
            name: match option.kind.as_str() {
                "allow_always" => format!("Always {always}everywhere"),
                _ => option.name,
            },
            ..option
        })
        .collect();
    let step = PermissionStep {
        options,
        ..permission("test", command_call("Run the tests", command), Some("once"))
    };
    seed(
        &world,
        vec![script(
            "go",
            vec![Step::Permission(step), text("answered"), finish()],
        )],
    );
    let pty = open(&world, size, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, LAST_BUTTON, 10).await?;
    assert_screen(&pty, "$ cargo test --package");
    assert_screen(&pty, "↓ ");
    press(&pty, END).await?;
    wait_screen(&pty, "everywhere", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_change_longer_than_the_card_says_how_much_is_hidden() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let added = (1..=40)
        .map(|line| format!("new line {line}\n"))
        .collect::<String>();
    let edit = json!({
        "toolCallId": "edit",
        "kind": "edit",
        "title": "Edit notes.txt",
        "content": [{
            "type": "diff",
            "path": "notes.txt",
            "oldText": "old line\nkept line\n",
            "newText": format!("{added}kept line\n"),
        }],
        "locations": [{"path": "notes.txt"}],
    });
    seed(
        &world,
        vec![script(
            "go",
            vec![
                Step::Permission(permission("edit", edit, Some("once"))),
                text("answered"),
                finish(),
            ],
        )],
    );
    let pty = open(&world, NARROW, &[])?;
    send(&pty, "go").await?;
    wait_screen(&pty, LAST_BUTTON, 10).await?;
    for shown in ["Edit notes.txt", "-old line", "+new line 1", "↓ "] {
        assert_screen(&pty, shown);
    }
    assert_screen_absent(&pty, "+new line 40");
    press(&pty, END).await?;
    wait_screen(&pty, "+new line 40", 5).await?;
    assert_screen(&pty, " kept line");
    assert_screen(&pty, "↑ ");
    assert_screen(&pty, "Allow once");
    pty.write(ENTER)?;
    wait_screen(&pty, "answered", 8).await?;
    close(pty, &world).await
}
