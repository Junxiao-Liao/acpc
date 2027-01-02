use super::support::*;

const ROWS_FOR_EVERY_ECHO: u16 = 140;

const EDITING_STAGES: [(&str, &[&[u8]], &str); 15] = [
    (
        "ctrl+backspace word",
        &[b"aa bb", b"\x1b[127;5u", b"cc"],
        "echo(model-alpha): aa cc",
    ),
    (
        "ctrl+backspace punctuation run",
        &[b"ab--cd", b"\x1b[127;5u", b"\x1b[127;5u", b"X"],
        "echo(model-alpha): abX",
    ),
    (
        "ctrl+left",
        &[b"red blue", b"\x1b[1;5D", b"X"],
        "echo(model-alpha): red Xblue",
    ),
    (
        "ctrl+right",
        &[b"red blue", b"\x1b[H", b"\x1b[1;5C", b"X"],
        "echo(model-alpha): red Xblue",
    ),
    (
        "alt+left",
        &[b"go far", b"\x1b[1;3D", b"X"],
        "echo(model-alpha): go Xfar",
    ),
    (
        "alt+right",
        &[b"go far", b"\x1b[H", b"\x1b[1;3C", b"X"],
        "echo(model-alpha): go Xfar",
    ),
    (
        "ctrl+delete",
        &[b"big dog", b"\x1b[H", b"\x1b[3;5~"],
        "echo(model-alpha): dog",
    ),
    (
        "ctrl+w word",
        &[b"aa bb", b"\x17", b"cc"],
        "echo(model-alpha): aa cc",
    ),
    (
        "ctrl+h char",
        &[b"aa bb", b"\x08", b"cc"],
        "echo(model-alpha): aa bcc",
    ),
    (
        "alt+d forward word",
        &[b"big dog", b"\x1b[H", b"\x1bd"],
        "echo(model-alpha): dog",
    ),
    (
        "alt+backspace",
        &[b"aa bb", b"\x1b\x7f", b"cc"],
        "echo(model-alpha): aa cc",
    ),
    (
        "alt+delete",
        &[b"big dog", b"\x1b[H", b"\x1b[3;3~"],
        "echo(model-alpha): dog",
    ),
    (
        "home end",
        &[b"mid", b"\x1b[H", b"X", b"\x1b[F", b"Y"],
        "echo(model-alpha): XmidY",
    ),
    (
        "undo redo",
        &[b"abc", b"\x1a", b"\x1a", b"\x19"],
        "echo(model-alpha): ab",
    ),
    (
        "ctrl+u is unbound",
        &[b"keep", b"\x15"],
        "echo(model-alpha): keep",
    ),
];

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

async fn send_keys_and_wait_for_the_echo(
    pty: &PtySessionHandle,
    keys: &[&[u8]],
) -> anyhow::Result<String> {
    let echoes = echo_count(&pty.screen_text()) + 1;
    for chunk in keys {
        pty.write(chunk)?;
    }
    pty.write(ENTER)?;
    wait_until_screen(
        pty,
        &format!("echo {echoes} and the end of the turn"),
        |screen| echo_count(screen) == echoes && screen.contains(COMPOSER),
    )
    .await
}

async fn keyboard_stage(
    pty: &PtySessionHandle,
    label: &str,
    keys: &[&[u8]],
    expected: &str,
) -> anyhow::Result<()> {
    let screen = send_keys_and_wait_for_the_echo(pty, keys).await?;
    let last = screen
        .lines()
        .rfind(|line| line.contains("echo(model-alpha)"))
        .unwrap_or_default();
    anyhow::ensure!(
        last.contains(expected),
        "{label}: expected {expected:?} in echo {last:?}; screen:\n{screen}"
    );
    Ok(())
}

async fn exercise_multiline_editing(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let keys = [
        &b"l1"[..],
        b"\x1b\r",
        b"l2",
        b"\x1b[1;5H",
        b"S",
        b"\x1b[1;5F",
        b"E",
    ];
    send_keys_and_wait_for_the_echo(pty, &keys).await?;
    assert_screen(pty, "Sl1");
    assert_screen(pty, "l2E");

    let keys = [&b"k1"[..], b"\x1b\r", b"k2", b"\x1b[H", b"X"];
    send_keys_and_wait_for_the_echo(pty, &keys).await?;
    assert_screen(pty, "Xk2");
    Ok(())
}

async fn exercise_resume_filter_editing(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/resume").await?;
    wait_screen(pty, "Enter open", 5).await?;
    press_and_wait_for_text(pty, b"alpha beta", "alpha beta").await?;
    press_and_wait_until_gone(pty, b"\x1b[127;5u", "alpha beta").await?;
    press_and_wait_for_text(pty, b"gamma", "alpha gamma").await?;
    press_and_wait_until_gone(pty, b"\x17", "alpha gamma").await?;
    press_and_wait_for_text(pty, b"delta", "alpha delta").await?;
    press_and_wait_until_gone(pty, b"\x08", "alpha delta").await?;
    assert_screen(pty, "alpha delt");
    press_and_wait_for_text(pty, b"epsilon", "alpha deltepsilon").await?;
    pty.write(b"\x1b[H")?;
    pty.write(b"\x1b[1;5C")?;
    press_and_wait_until_gone(pty, b"\x1bd", "deltepsilon").await?;
    assert_screen(pty, "alpha");
    press_and_wait_for_text(pty, ESC, "title, folder or harness").await?;
    press_and_wait_until_gone(pty, ESC, "Enter open").await?;
    Ok(())
}

#[tokio::test]
async fn composer_keyboard_parity() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS_FOR_EVERY_ECHO)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    let mut completed = 0usize;
    for (label, keys, expected) in &EDITING_STAGES {
        keyboard_stage(&pty, label, keys, expected).await?;
        completed += 1;
    }

    exercise_multiline_editing(&pty).await?;
    exercise_resume_filter_editing(&pty).await?;

    let outcome = exit_success(pty, "keyboard parity TUI").await?;
    let output = String::from_utf8_lossy(&outcome.output);
    assert!(
        cfg!(windows) || output.contains("\x1b[>1u"),
        "kitty disambiguate escape codes were not enabled"
    );
    assert!(
        cfg!(windows) || output.contains("\x1b[<1u"),
        "kitty keyboard enhancement flags were not popped on exit"
    );
    assert_eq!(completed, 15, "not all echo stages completed");
    world.assert_clean_fixture();
    Ok(())
}
