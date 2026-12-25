pub use acpc_e2e::orchestration_support::research::*;
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, LEFT, RIGHT, assert_screen, assert_screen_absent, click_text, exit_tui,
    settle, wait_screen, wait_screen_clear,
};

pub const END: &[u8] = b"\x1b[F";
pub const READY: &str = "Type a message";

pub fn spawn_tui(
    world: &AcpcWorld,
    (columns, rows): (u16, u16),
    extra: &[&str],
    env: &[(&str, &str)],
) -> anyhow::Result<PtySessionHandle> {
    let data_dir = world.data_dir.display().to_string();
    let args: Vec<String> = ["--data-dir", &data_dir]
        .iter()
        .chain(extra)
        .map(|arg| (*arg).to_owned())
        .collect();
    let env: Vec<_> = env
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &args,
        &env,
        &world.workspace,
        columns,
        rows,
    )
}

pub async fn start_tui(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<PtySessionHandle> {
    world.seed_fake_harness("lead", scenario);
    let pty = spawn_tui(world, (120, 36), &[], &[])?;
    wait_screen(&pty, READY, 10).await?;
    Ok(pty)
}

pub async fn send(pty: &PtySessionHandle, line: &str) -> anyhow::Result<()> {
    pty.write_str(line)?;
    settle(150).await;
    pty.write(ENTER)
}

pub async fn close(world: &AcpcWorld, pty: PtySessionHandle) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    assert_logs_clean(&[role_paths(world, "lead").0]);
    Ok(())
}
