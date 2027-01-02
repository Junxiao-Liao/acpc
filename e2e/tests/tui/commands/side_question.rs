use super::support::*;

fn scenario_with_a_waiting_turn(world: &AcpcWorld, release: &Path) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.prompts.push(PromptScript {
        steps: vec![
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: Some(20_000),
            },
            text("the long work ended"),
            finish(),
        ],
        ..echo_prompt_script()
    });
    scenario
}

#[tokio::test]
async fn a_side_question_is_answered_while_the_agent_works() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-long-work");
    seed_python_trio(&world, &scenario_with_a_waiting_turn(&world, &release))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    let remember = "remember the blue door";
    send_and_wait_for_the_end(&pty, remember, &format!("echo(model-alpha): {remember}")).await?;
    type_line(&pty, "long work").await?;
    wait_screen(&pty, "working", 10).await?;

    type_line(&pty, "/btw which door?").await?;
    wait_screen(&pty, "Side question · main", 5).await?;
    wait_screen(&pty, "echo(model-alpha): <earlier_conversation>", 10).await?;
    wait_screen_clear(&pty, &["Answering"], 10).await?;
    for text in ["remember the blue door", "long work", "Do not continue"] {
        scroll_until_seen(&pty, text).await?;
    }
    assert_screen_absent(&pty, "  which door?");
    press_and_wait_for_text(&pty, HOME, "  which door?").await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Side question · main"], 5).await?;
    assert_screen_absent(&pty, "Do not continue");

    std::fs::write(&release, "go")?;
    wait_screen(&pty, "the long work ended", 10).await?;
    exit_success(pty, "side question TUI").await?;
    let listed = world.run(&["sessions"], 15).await;
    assert_eq!(listed.stdout.lines().count(), 1, "{}", listed.stdout);
    world.assert_clean_fixture();
    Ok(())
}

fn side_question(screen: &str) -> Vec<String> {
    screen
        .lines()
        .skip_while(|line| !line.contains("Side question · main"))
        .filter(|line| !line.contains("working"))
        .map(str::to_owned)
        .collect()
}

async fn scroll_until_seen(pty: &PtySessionHandle, needle: &str) -> anyhow::Result<()> {
    loop {
        let rows = side_question(&pty.screen_text());
        if rows.iter().any(|row| row.contains(needle)) {
            return Ok(());
        }
        let awaited = format!("a further row of the side question, which lacks {needle:?}");
        pty.write(DOWN)?;
        wait_until_screen(pty, &awaited, |screen| side_question(screen) != rows).await?;
    }
}

#[tokio::test]
async fn a_side_question_needs_a_question() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/btw ").await?;
    wait_screen(&pty, "Usage: /btw <question>", 5).await?;
    assert_screen(&pty, "▸ /btw");
    exit_success(pty, "empty side question TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
