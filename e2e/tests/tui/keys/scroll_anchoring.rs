use super::support::*;

#[tokio::test]
async fn scroll_anchoring() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    let mut steps = Vec::new();
    for index in 0..48 {
        steps.push(Step::Update {
            update: json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": format!("stream-line-{index:03}\n")},
            }),
        });
        steps.push(Step::Delay { ms: 25 });
    }
    steps.push(text("stream end"));
    steps.push(finish());
    scenario.prompts = vec![PromptScript {
        expect_text: Some("stream test".into()),
        ack: None,
        steps,
    }];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "stream test").await?;
    wait_screen(&pty, "stream-line-012", 4).await?;
    pty.write(b"\x1b[5~")?;
    settle(150).await;
    let before =
        screen_row(&pty.screen_text(), "stream-line-012").expect("anchor line after scrolling up");
    settle(550).await;
    let after = screen_row(&pty.screen_text(), "stream-line-012");
    assert_eq!(
        after,
        Some(before),
        "streaming dragged the viewport while scrolled up: before row {before}, after row {after:?}\n{}",
        pty.screen_text()
    );
    assert_screen(&pty, "↓");
    assert_screen(&pty, "below");
    pty.write(b"\x1b[F")?;
    wait_screen(&pty, "stream end", 4).await?;
    settle(350).await;
    assert!(
        screen_row(&pty.screen_text(), "stream end").is_some(),
        "stream end missing after jumping to bottom:\n{}",
        pty.screen_text()
    );
    assert_screen_absent(&pty, "↓");
    let final_screen = pty.screen_text();
    exit_success(pty, "scroll anchoring TUI").await?;
    assert!(
        final_screen.contains("stream end"),
        "stream output missing:\n{final_screen}"
    );
    world.assert_clean_fixture();
    Ok(())
}
