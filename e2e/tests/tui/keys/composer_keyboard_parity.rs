use super::support::*;

pub fn echo_prompt_script() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }
}

pub fn generic_echo_scenario(log_file: &Path) -> Scenario {
    let mut scenario = pty_mock_scenario(log_file);
    scenario.prompts = vec![echo_prompt_script()];
    scenario.repeat_last_prompt = true;
    scenario
}

pub fn echo_count(screen: &str) -> usize {
    screen.matches("echo(model-alpha):").count()
}

pub async fn wait_echo_increase(
    pty: &PtySessionHandle,
    before: usize,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let screen = pty.screen_text();
        if echo_count(&screen) > before {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("echo did not arrive; screen:\n{screen}");
        }
        settle(50).await;
    }
}

pub async fn keyboard_stage(
    pty: &PtySessionHandle,
    label: &str,
    keys: &[&[u8]],
    expected: &str,
) -> anyhow::Result<()> {
    let before = echo_count(&pty.screen_text());
    for chunk in keys {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(pty, before, 6).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen
        .lines()
        .filter(|line| line.contains("echo(model-alpha)"))
        .collect();
    let last = lines.last().copied().unwrap_or_default();
    anyhow::ensure!(
        last.contains(expected),
        "{label}: expected {expected:?} in echo {last:?}; screen:\n{screen}"
    );
    Ok(())
}

async fn exercise_multiline_editing(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let before = echo_count(&pty.screen_text());
    for chunk in [
        &b"l1"[..],
        b"\x1b\r",
        b"l2",
        b"\x1b[1;5H",
        b"S",
        b"\x1b[1;5F",
        b"E",
    ] {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(pty, before, 6).await?;
    assert_screen(pty, "Sl1");
    assert_screen(pty, "l2E");

    let before = echo_count(&pty.screen_text());
    for chunk in [&b"k1"[..], b"\x1b\r", b"k2", b"\x1b[H", b"X"] {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(pty, before, 6).await?;
    assert_screen(pty, "Xk2");
    Ok(())
}

async fn exercise_resume_filter_editing(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/resume").await?;
    wait_screen(pty, "Enter resume", 5).await?;
    pty.write_str("alpha beta")?;
    settle(300).await;
    pty.write(b"\x1b[127;5u")?;
    settle(300).await;
    pty.write_str("gamma")?;
    settle(300).await;
    assert_screen(pty, "alpha gamma");
    pty.write(b"\x17")?;
    settle(300).await;
    pty.write_str("delta")?;
    settle(300).await;
    pty.write(b"\x08")?;
    settle(300).await;
    pty.write_str("epsilon")?;
    settle(300).await;
    assert_screen(pty, "alpha epsilon");
    pty.write(b"\x1b[H")?;
    settle(150).await;
    pty.write(b"\x1b[1;5C")?;
    settle(150).await;
    pty.write(b"\x1bd")?;
    settle(300).await;
    assert_screen_absent(pty, "alpha epsilon");
    assert_screen(pty, "alpha");
    pty.write(ESC)?;
    settle(300).await;
    Ok(())
}

#[tokio::test]
async fn composer_keyboard_parity() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, 80)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    let stages: [(&str, Vec<&[u8]>, &str); 15] = [
        (
            "ctrl+backspace word",
            vec![b"aa bb", b"\x1b[127;5u", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "ctrl+backspace punctuation run",
            vec![b"ab--cd", b"\x1b[127;5u", b"\x1b[127;5u", b"X"],
            "echo(model-alpha): abX",
        ),
        (
            "ctrl+left",
            vec![b"red blue", b"\x1b[1;5D", b"X"],
            "echo(model-alpha): red Xblue",
        ),
        (
            "ctrl+right",
            vec![b"red blue", b"\x1b[H", b"\x1b[1;5C", b"X"],
            "echo(model-alpha): red Xblue",
        ),
        (
            "alt+left",
            vec![b"go far", b"\x1b[1;3D", b"X"],
            "echo(model-alpha): go Xfar",
        ),
        (
            "alt+right",
            vec![b"go far", b"\x1b[H", b"\x1b[1;3C", b"X"],
            "echo(model-alpha): go Xfar",
        ),
        (
            "ctrl+delete",
            vec![b"big dog", b"\x1b[H", b"\x1b[3;5~"],
            "echo(model-alpha): dog",
        ),
        (
            "ctrl+w word",
            vec![b"aa bb", b"\x17", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "legacy ctrl+h word",
            vec![b"aa bb", b"\x08", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "alt+d forward word",
            vec![b"big dog", b"\x1b[H", b"\x1bd"],
            "echo(model-alpha): dog",
        ),
        (
            "alt+backspace",
            vec![b"aa bb", b"\x1b\x7f", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "alt+delete",
            vec![b"big dog", b"\x1b[H", b"\x1b[3;3~"],
            "echo(model-alpha): dog",
        ),
        (
            "home end",
            vec![b"mid", b"\x1b[H", b"X", b"\x1b[F", b"Y"],
            "echo(model-alpha): XmidY",
        ),
        (
            "undo redo",
            vec![b"abc", b"\x1a", b"\x1a", b"\x19"],
            "echo(model-alpha): ab",
        ),
        (
            "ctrl+u is unbound",
            vec![b"keep", b"\x15"],
            "echo(model-alpha): keep",
        ),
    ];
    let mut completed = 0usize;
    for (label, keys, expected) in &stages {
        keyboard_stage(&pty, label, keys, expected).await?;
        completed += 1;
    }

    exercise_multiline_editing(&pty).await?;
    exercise_resume_filter_editing(&pty).await?;

    let outcome = exit_success(pty, "keyboard parity TUI").await?;
    let output = String::from_utf8_lossy(&outcome.output);
    assert!(
        output.contains("\x1b[>1u"),
        "kitty disambiguate escape codes were not enabled"
    );
    assert!(
        output.contains("\x1b[<u"),
        "kitty keyboard enhancement flags were not popped on exit"
    );
    assert_eq!(completed, 15, "not all echo stages completed");
    world.assert_clean_fixture();
    Ok(())
}
