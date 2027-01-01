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
async fn a_small_terminal_shows_that_the_command_list_goes_on() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/")?;
    wait_screen(&pty, "▸ /connect", 5).await?;
    let marks = || {
        let screen = pty.screen_text();
        let list = screen.lines().skip_while(|line| !line.contains("Commands"));
        list.skip(1)
            .take_while(|line| !line.contains("│───"))
            .filter_map(|line| line.chars().rfind(|mark| matches!(mark, '│' | '┃')))
            .collect::<String>()
    };
    let at_top = marks();
    anyhow::ensure!(at_top.starts_with('┃') && at_top.ends_with('│'), "{at_top}");
    focus_row_down(&pty, "/help", 15).await?;
    let at_bottom = marks();
    anyhow::ensure!(
        at_bottom.starts_with('│') && at_bottom.ends_with('┃'),
        "{at_bottom}"
    );
    exit_success(pty, "small command list TUI").await?;
    Ok(())
}

async fn wait_slash_row(
    pty: &PtySessionHandle,
    command: &str,
    needle: &str,
) -> anyhow::Result<String> {
    for _ in 0..50 {
        let row = slash_popup_row(&pty.screen_text(), command);
        if row.contains(needle) {
            return Ok(row);
        }
        settle(100).await;
    }
    anyhow::bail!(
        "slash row for {command} did not contain {needle:?}:\n{}",
        pty.screen_text()
    )
}

async fn assert_canonical_commands_listed(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("/")?;
    wait_screen(pty, "Add, log in to and choose harnesses", 5).await?;
    pty.write(DOWN)?;
    settle(150).await;
    wait_screen(pty, "Set lead, middle and workers with model and effort", 5).await?;
    wait_screen(pty, "/tiers (/tier, /fusion, /model, /effort)", 5).await?;
    let tiers_row = slash_popup_row(&pty.screen_text(), "/tiers");
    assert!(
        tiers_row.contains("Set lead, middle and workers with model and effort")
            && !tiers_row.contains('…'),
        "/tiers row is clipped: {tiers_row}"
    );
    for command in [
        "/connect",
        "/tiers",
        "/theme",
        "/resume",
        "/new",
        "/remote-control",
        "/copy",
        "/fork",
    ] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing from slash popup rows:\n{}",
            pty.screen_text()
        );
    }
    for _ in 0..12 {
        pty.write(DOWN)?;
        settle(60).await;
    }
    for command in ["/export", "/tree", "/profile", "/help"] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing after scrolling slash popup:\n{}",
            pty.screen_text()
        );
    }
    assert_screen_absent(pty, "/setup");
    assert_screen_absent(pty, "/switch");
    assert_screen_absent(pty, "Alias for");
    assert_screen_absent(pty, "(alias");
    clear_composer(pty, 1).await?;
    settle(200).await;

    Ok(())
}

async fn assert_connect_aliases_stay_compact(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_text(pty, "/harnesses").await?;
    wait_slash_row(pty, "/connect", "/harnesses").await?;
    pty.write(ENTER)?;
    wait_screen(pty, "Configured", 5).await?;
    close_overlay_with_esc(pty, "Configured").await?;
    type_text(pty, "/login").await?;
    let row = wait_slash_row(pty, "/connect", "/login").await?;
    assert!(
        !row.contains("(alias"),
        "/login alias did not use compact inline form: {row}"
    );
    clear_composer(pty, 6).await?;
    settle(200).await;

    Ok(())
}

async fn assert_export_ranks_above_effort_alias(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_text(pty, "/e").await?;
    wait_screen(pty, "Save the conversation as Markdown", 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let export_row = lines
        .iter()
        .position(|line| line.contains("Save the conversation as Markdown"))
        .expect("export row");
    let effort_row = lines
        .iter()
        .position(|line| line.contains("/effort") && line.contains("/tiers"))
        .unwrap_or(lines.len());
    assert!(
        export_row < effort_row,
        "/e ranked the /effort alias above canonical /export:\n{screen}"
    );
    clear_composer(pty, 2).await?;
    settle(200).await;

    Ok(())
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

    assert_canonical_commands_listed(&pty).await?;
    type_text(&pty, "/fusion").await?;
    let row = wait_slash_row(&pty, "/tiers", "/fusion").await?;
    assert!(
        !row.contains("(alias"),
        "/fusion alias did not use compact inline form: {row}"
    );
    pty.write(ENTER)?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    close_overlay_with_esc(&pty, TIERS_SCREEN).await?;

    type_text(&pty, "/effort").await?;
    wait_slash_row(&pty, "/tiers", "/effort").await?;
    clear_composer(&pty, 7).await?;
    settle(200).await;
    type_text(&pty, "/model").await?;
    wait_slash_row(&pty, "/tiers", "/model").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    close_overlay_with_esc(&pty, TIERS_SCREEN).await?;

    assert_connect_aliases_stay_compact(&pty).await?;
    type_text(&pty, "/rewind").await?;
    let row = wait_slash_row(&pty, "/tree", "/rewind").await?;
    assert!(
        !row.contains("(alias"),
        "/rewind alias did not use compact inline form: {row}"
    );
    pty.write(ENTER)?;
    wait_screen(&pty, "acpc › Tree", 4).await?;
    close_overlay_with_esc(&pty, "acpc › Tree").await?;

    type_text(&pty, "/config").await?;
    settle(500).await;
    assert_screen_absent(&pty, "(alias");
    clear_composer(&pty, 7).await?;
    settle(200).await;

    assert_export_ranks_above_effort_alias(&pty).await?;
    type_line(&pty, "/help").await?;
    wait_screen(&pty, "acpc › Help", 5).await?;
    assert_screen(&pty, "/connect");
    assert_screen(&pty, "/tiers");
    assert_screen_absent(&pty, "/setup");
    assert_screen_absent(&pty, "/switch");
    pty.write(END)?;
    wait_screen(&pty, "Alt+T", 5).await?;
    pty.write(ESC)?;
    settle(300).await;
    exit_success(pty, "slash alias TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
