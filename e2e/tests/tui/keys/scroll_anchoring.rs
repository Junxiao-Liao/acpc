use super::support::*;

const LINES_BEFORE_SCROLLING_UP: usize = 30;
const LINES_AFTER_SCROLLING_UP: usize = 18;

fn lines_below(screen: &str) -> usize {
    screen
        .lines()
        .find_map(|line| line.split_once("↓ ")?.1.split_once(" below"))
        .and_then(|(count, _)| count.split_whitespace().next()?.parse().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn scroll_anchoring() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    let mut steps = Vec::new();
    let go_on = world.path("go-on-streaming");
    for index in 0..48 {
        if index == LINES_BEFORE_SCROLLING_UP {
            steps.push(Step::WaitFile {
                path: go_on.display().to_string(),
                timeout_ms: None,
            });
        }
        steps.push(Step::Update {
            update: json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": format!("stream-line-{index:03}\n")},
            }),
        });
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
    wait_screen(&pty, "stream-line-029", 4).await?;
    let scrolled_up = press_and_wait_until_gone(&pty, b"\x1b[5~", "stream-line-029").await?;
    let before = screen_row(&scrolled_up, "stream-line-012").expect("anchor line");
    let below = lines_below(&scrolled_up);
    anyhow::ensure!(below > 0, "no lines below:\n{scrolled_up}");
    std::fs::write(&go_on, "")?;
    let screen = pty
        .wait_until_screen("the lines that arrived below", |screen| {
            lines_below(screen) >= below + LINES_AFTER_SCROLLING_UP
        })
        .await?;
    let after = screen_row(&screen, "stream-line-012");
    assert_eq!(
        after,
        Some(before),
        "streaming dragged the viewport while scrolled up: before row {before}, after row {after:?}\n{}",
        pty.screen_text()
    );
    pty.write(b"\x1b[F")?;
    wait_screen(&pty, "stream end", 4).await?;
    wait_screen(&pty, COMPOSER, 4).await?;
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
