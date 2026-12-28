use super::support::*;
use acpc_e2e::failure_details::ShownChild;

pub fn run_plain(
    world: &AcpcWorld,
    input: &str,
    timeout_secs: u64,
) -> anyhow::Result<(i32, String, String)> {
    let mut child = std::process::Command::new(resolve_acpc_bin())
        .arg("--plain")
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("--data-dir")
        .arg(&world.data_dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .context("plain stdin missing")?
        .write_all(input.as_bytes())?;
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait()? {
            Some(_) => {
                let output = child.shown_wait_with_output()?;
                return Ok((
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                ));
            }
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                anyhow::bail!("plain mode did not exit within {timeout_secs}s");
            }
        }
    }
}

#[tokio::test]
async fn plain_features() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;
    let (code, stdout, stderr) = run_plain(
        &world,
        "/model\n/model beta\n/model model-beta\n/login\nping model\n",
        30,
    )?;
    ensure!(code == 0, "plain feature check failed: {stderr}");
    ensure!(
        stderr.contains("model-alpha") && stderr.contains("model-beta"),
        "missing immediate available models on /model: {stderr}"
    );
    ensure!(
        stderr.contains("Model: model-beta"),
        "missing model switch: {stderr}"
    );
    ensure!(
        stderr.contains("https://auth.example.invalid/device"),
        "missing login URL: {stderr}"
    );
    ensure!(
        stderr.contains("ABCD-1234"),
        "missing login device code: {stderr}"
    );
    ensure!(
        stdout.contains("echo(model-beta): ping model"),
        "missing updated model response: {stdout}"
    );
    Ok(())
}

#[tokio::test]
async fn plain_mode_lets_the_person_choose_a_saved_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;
    let first = world.prompt("main", "first topic").await;
    let id = first.session_id().context("session id")?;
    let second = world.prompt("main", "second topic").await;
    ensure!(second.success(), "{}", second.stderr);
    let mut other = echo_scenario();
    other.agent_name = "another".into();
    other.session_id = "another-session".into();
    world.seed_fake_harness_as("other", &other, false);
    let open = |options: &[&str]| {
        let args = ["--data-dir", &world.data_dir.display().to_string()]
            .iter()
            .chain(options)
            .map(|argument| (*argument).to_owned())
            .collect::<Vec<_>>();
        let program = resolve_acpc_bin();
        PtySession::spawn(
            program.to_str().context("UTF-8 binary")?,
            &args,
            &[],
            &world.workspace,
        )
    };
    let pty = open(&["--plain", "-r"])?;
    pty.wait_for_text("first topic", 10).await?;
    pty.wait_for_text("Session: ", 5).await?;
    pty.write_str("7\r")?;
    pty.wait_for_text("there is no session 7", 5).await?;
    pty.write_str("2\r")?;
    pty.wait_for_text(&format!("Session: {id}"), 10).await?;
    pty.write_str("go on\r")?;
    pty.wait_for_text("echo(model-alpha): go on", 10).await?;
    pty.write(acpc_e2e::tui_support::END_OF_INPUT)?;
    ensure!(pty.wait_exit(10).await?.status.success());

    let short = id.get(..8).context("short id")?;
    let pty = open(&["-r", short, "--harness", "other"])?;
    pty.wait_for_text("main → other", 10).await?;
    pty.write_str("still here\r")?;
    pty.wait_for_text("echo(model-alpha): still here", 10)
        .await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
