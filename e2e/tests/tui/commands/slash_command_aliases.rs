use super::support::*;

pub async fn type_text(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    for ch in value.chars() {
        pty.write_str(&ch.to_string())?;
        settle(40).await;
    }
    Ok(())
}

pub async fn clear_composer(pty: &PtySessionHandle, count: usize) -> anyhow::Result<()> {
    for _ in 0..count {
        pty.write(b"\x7f")?;
        settle(30).await;
    }
    Ok(())
}

pub fn slash_popup_row(screen: &str, command: &str) -> String {
    for line in screen.lines() {
        let stripped = line.trim().trim_start_matches(['│', '▸']).trim();
        let prefixed = stripped.len() > command.len()
            && stripped.starts_with(command)
            && stripped.as_bytes()[command.len()] == b' ';
        if stripped == command || prefixed {
            return stripped.to_owned();
        }
    }
    String::new()
}

#[tokio::test]
async fn slash_command_aliases() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "seed turn").await?;
    wait_screen(&pty, "echo(model-alpha): seed turn", 8).await?;

    pty.write_str("/")?;
    wait_screen(&pty, "Connect, configure, and authenticate", 5).await?;
    for command in [
        "/connect", "/tiers", "/theme", "/resume", "/new", "/bridge", "/copy", "/fork",
    ] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing from slash popup rows:\n{}",
            pty.screen_text()
        );
    }
    for _ in 0..10 {
        pty.write(DOWN)?;
        settle(60).await;
    }
    for command in ["/export", "/tree", "/help"] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing after scrolling slash popup:\n{}",
            pty.screen_text()
        );
    }
    assert_screen_absent(&pty, "/setup");
    assert_screen_absent(&pty, "/switch");
    assert_screen_absent(&pty, "Alias for");
    assert_screen_absent(&pty, "(alias");
    clear_composer(&pty, 1).await?;
    settle(200).await;

    type_text(&pty, "/fusion").await?;
    wait_screen(&pty, "(alias /fusion)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    type_text(&pty, "/effort").await?;
    wait_screen(&pty, "(alias /effort)", 5).await?;
    clear_composer(&pty, 7).await?;
    settle(200).await;
    type_text(&pty, "/model").await?;
    wait_screen(&pty, "(alias /model)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    type_text(&pty, "/harnesses").await?;
    wait_screen(&pty, "(alias /harnesses)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Configured", 5).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    type_text(&pty, "/login").await?;
    wait_screen(&pty, "(alias /login)", 5).await?;
    let screen = pty.screen_text();
    let row = screen
        .lines()
        .find(|line| line.contains("(alias /login)"))
        .unwrap_or_default();
    assert!(
        row.contains("/connect"),
        "/login alias did not resolve to /connect:\n{screen}"
    );
    clear_composer(&pty, 6).await?;
    settle(200).await;

    type_text(&pty, "/rewind").await?;
    wait_screen(&pty, "(alias /rewind)", 5).await?;
    let screen = pty.screen_text();
    let row = screen
        .lines()
        .find(|line| line.contains("(alias /rewind)"))
        .unwrap_or_default();
    assert!(
        row.contains("/tree"),
        "/rewind alias did not resolve to /tree:\n{screen}"
    );
    pty.write(ENTER)?;
    wait_screen(&pty, "Conversation tree", 4).await?;
    close_overlay_with_esc(&pty, "Conversation tree").await?;

    type_text(&pty, "/config").await?;
    settle(500).await;
    assert_screen_absent(&pty, "(alias");
    assert_screen_absent(&pty, "Configure 1/2/3-tier");
    clear_composer(&pty, 7).await?;
    settle(200).await;

    type_text(&pty, "/e").await?;
    wait_screen(&pty, "Export transcript as Markdown", 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let export_row = lines
        .iter()
        .position(|line| line.contains("Export transcript as Markdown"))
        .expect("export row");
    let effort_row = lines
        .iter()
        .position(|line| line.contains("(alias /effort)"))
        .unwrap_or(lines.len());
    assert!(
        export_row < effort_row,
        "/e ranked the /effort alias above canonical /export:\n{screen}"
    );
    clear_composer(&pty, 2).await?;
    settle(200).await;

    type_line(&pty, "/help").await?;
    wait_screen(&pty, "Ctrl+C", 5).await?;
    assert_screen(&pty, "/connect");
    assert_screen(&pty, "/tiers");
    assert_screen_absent(&pty, "/setup");
    assert_screen_absent(&pty, "/switch");
    pty.write(ESC)?;
    settle(300).await;
    exit_success(pty, "slash alias TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
