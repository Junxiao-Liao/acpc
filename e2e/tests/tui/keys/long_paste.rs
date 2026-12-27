use super::support::*;

const LEFT: &str = "\x1b[D";
const BACKSPACE: &str = "\x7f";
const DELETE: &str = "\x1b[3~";
const CTRL_Z: &str = "\x1a";

fn lines_of(name: &str) -> String {
    (1..=12)
        .map(|line| format!("{name} {line}."))
        .collect::<Vec<_>>()
        .join("\n")
}

fn paste(text: &str) -> String {
    format!("\x1b[200~{text}\x1b[201~")
}

#[tokio::test]
async fn a_long_paste_is_one_element_in_the_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: Some(format!("start{} [Pasted 12 lines] end", lines_of("third"))),
        ack: None,
        steps: vec![text("the pastes arrived"), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    pty.write_str("start")?;
    pty.write_str(&paste(&lines_of("first")))?;
    pty.write_str(&paste(&lines_of("second")))?;
    pty.write_str("end")?;
    wait_screen(&pty, "start[Pasted 12 lines][Pasted 12 lines]end", 5).await?;
    pty.write_str(&LEFT.repeat(4))?;
    pty.write_str("|")?;
    wait_screen(&pty, "start[Pasted 12 lines]|[Pasted 12 lines]end", 5).await?;
    pty.write_str(&BACKSPACE.repeat(2))?;
    wait_screen(&pty, "start[Pasted 12 lines]end", 5).await?;
    pty.write_str(&paste(&lines_of("third")))?;
    wait_screen(&pty, "start[Pasted 12 lines][Pasted 12 lines]end", 5).await?;
    pty.write_str(DELETE)?;
    wait_screen(&pty, "start[Pasted 12 lines]end", 5).await?;
    pty.write_str(CTRL_Z)?;
    wait_screen(&pty, "start[Pasted 12 lines][Pasted 12 lines]end", 5).await?;
    pty.write_str(DELETE)?;
    wait_screen(&pty, "start[Pasted 12 lines]end", 5).await?;
    pty.write_str(" [Pasted 12 lines] \r")?;
    wait_screen(&pty, "the pastes arrived", 8).await?;
    exit_success(pty, "long paste TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
