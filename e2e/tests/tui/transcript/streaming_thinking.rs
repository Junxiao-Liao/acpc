use super::support::*;

fn thinking_chunk(message_id: &str, text: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "agent_thought_chunk",
            "messageId": message_id,
            "content": {"type": "text", "text": text},
        }),
    }
}

fn live_thinking_row(screen: &str, collapsed: bool) -> anyhow::Result<u16> {
    let glyph = if collapsed {
        "▸ Thinking"
    } else {
        "▾ Thinking"
    };
    screen
        .lines()
        .position(|line| line.contains(glyph) && line.contains('…'))
        .map(|index| index as u16 + 1)
        .ok_or_else(|| anyhow::anyhow!("missing live thinking header:\n{screen}"))
}

async fn wait_for_live_thinking_row(pty: &PtySessionHandle) -> anyhow::Result<String> {
    wait_until_screen(pty, "the counted lines of the live thought", |screen| {
        let is_counted = |line: &str| line.contains("▸ Thinking") && line.contains("(1 line)");
        screen.lines().any(is_counted)
    })
    .await
}

fn thought_prompts(
    release_first: &Path,
    release_first_finish: &Path,
    release_second: &Path,
) -> Vec<PromptScript> {
    vec![
        PromptScript {
            expect_text: Some("stream thought".into()),
            ack: None,
            steps: vec![
                thinking_chunk("first-live-thought", "COPY_THOUGHT_ALPHA copy-end-alpha\n"),
                Step::WaitFile {
                    path: release_first.display().to_string(),
                    timeout_ms: Some(8_000),
                },
                thinking_chunk("first-live-thought", "COPY_THOUGHT_BETA copy-end-beta"),
                Step::WaitFile {
                    path: release_first_finish.display().to_string(),
                    timeout_ms: Some(8_000),
                },
                text("stream done"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("folded thought".into()),
            ack: None,
            steps: vec![
                thinking_chunk("second-live-thought", "COPY_THOUGHT_GAMMA copy-end-gamma\n"),
                Step::WaitFile {
                    path: release_second.display().to_string(),
                    timeout_ms: Some(8_000),
                },
                thinking_chunk("second-live-thought", "COPY_THOUGHT_DELTA copy-end-delta"),
                text("fold done"),
                finish(),
            ],
        },
    ]
}

async fn assert_second_thought_commits_collapsed(
    pty: &PtySessionHandle,
    release_second: &Path,
) -> anyhow::Result<String> {
    type_line(pty, "folded thought").await?;
    let screen = wait_for_live_thinking_row(pty).await?;
    assert!(
        !screen.contains("COPY_THOUGHT_GAMMA"),
        "second live thought did not start collapsed:\n{screen}"
    );
    std::fs::write(release_second, "release")?;
    wait_screen(pty, "fold done", 8).await?;
    wait_screen(pty, COMPOSER, 8).await?;
    let screen = pty.screen_text();
    let header = screen
        .lines()
        .find(|line| line.contains("▸ Thought"))
        .unwrap_or_else(|| panic!("default collapsed thought header missing:\n{screen}"));
    assert!(
        header.contains("(2 lines)"),
        "committed two-line thought used the wrong summary: {header:?}\n{screen}"
    );
    assert!(
        !screen.contains("COPY_THOUGHT_GAMMA") && !screen.contains("COPY_THOUGHT_DELTA"),
        "default committed thought body remained visible:\n{screen}"
    );

    Ok(screen)
}

#[tokio::test]
async fn streaming_thinking_is_incremental_and_preserves_fold_choice() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release_first = world.path("release-first-thought");
    let release_first_finish = world.path("release-first-finish");
    let release_second = world.path("release-second-thought");
    let mut scenario = pty_mock_scenario(&world);
    scenario.prompts = thought_prompts(&release_first, &release_first_finish, &release_second);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "stream thought").await?;
    let screen = wait_for_live_thinking_row(&pty).await?;
    let row = live_thinking_row(&screen, true)?;
    let header = screen.lines().nth(row as usize - 1).unwrap_or_default();
    assert!(
        header.contains("(1 line)"),
        "live collapsed thought did not count its first line: {header:?}\n{screen}"
    );
    assert!(
        !screen.contains("COPY_THOUGHT_ALPHA"),
        "collapsed live thought leaked its body:\n{screen}"
    );
    pty.write(&mouse_click(4, row))?;
    wait_screen(&pty, "COPY_THOUGHT_ALPHA", 4).await?;
    let expanded = pty.screen_text();
    live_thinking_row(&expanded, false)?;
    std::fs::write(&release_first, "release")?;
    wait_screen(&pty, "COPY_THOUGHT_BETA", 6).await?;
    assert_screen_absent(&pty, "stream done");
    std::fs::write(&release_first_finish, "release")?;
    wait_screen(&pty, "stream done", 6).await?;
    wait_until_screen(&pty, "the end of the turn", |screen| {
        screen.contains("▾ Thought ") && !screen.contains("working")
    })
    .await?;
    let committed = pty.screen_text();
    assert!(
        committed.contains("▾ Thought")
            && committed.contains("COPY_THOUGHT_ALPHA")
            && committed.contains("COPY_THOUGHT_BETA")
            && committed.contains("copy-end-beta"),
        "expanded live thought collapsed or lost lines when it committed:\n{committed}"
    );
    for forbidden in ["[+ expand]", "[- collapse]", "thinking ·"] {
        assert!(
            !committed.contains(forbidden),
            "obsolete thought chrome {forbidden:?} rendered:\n{committed}"
        );
    }

    let screen = assert_second_thought_commits_collapsed(&pty, &release_second).await?;
    let row = screen_row(&screen, "▸ Thought")?;
    pty.write(&mouse_click(4, row))?;
    wait_screen(&pty, "COPY_THOUGHT_DELTA", 4).await?;
    let expanded = pty.screen_text();
    assert!(
        expanded.contains("COPY_THOUGHT_GAMMA") && expanded.contains("copy-end-gamma"),
        "expanded committed thought dropped its first line or suffix:\n{expanded}"
    );
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["COPY_THOUGHT_GAMMA", "COPY_THOUGHT_DELTA"], 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "COPY_THOUGHT_DELTA", 4).await?;

    exit_success(pty, "streaming thought transcript TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
