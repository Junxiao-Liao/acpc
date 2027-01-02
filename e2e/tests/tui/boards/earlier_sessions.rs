use anyhow::Context;

use super::support::*;

#[tokio::test]
async fn a_reopened_session_shows_its_board_and_a_copy_only_reads_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let steps = vec![
        post("the port is 4000", &[]),
        text("alpha report"),
        finish(),
    ];
    seed_swarm(&world, vec![("alpha", steps)]);
    let completed = world
        .prompt_extra("lead", "/swarm find the port", &WITH_WORKERS)
        .await;
    assert!(completed.success(), "{completed:?}");
    let session = completed.session_id().context("session id")?;
    let mut args = vec!["--resume", session.as_str()];
    args.extend(WITH_WORKERS);
    let pty = open_tui(&world, (60, 32), &args).await?;
    wait_screen(&pty, "Swarm · 1 worker · 1 post", 20).await?;
    wait_screen_clear(&pty, &["Opening the session"], 20).await?;
    open_first_board(&pty).await?;
    assert_screen(&pty, "the port is 4000");
    send(&pty, "thanks").await?;
    wait_screen(&pty, "  You", 10).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter details", 10).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Enter details"], 10).await?;
    send(&pty, "/fork").await?;
    wait_screen(&pty, ", a copy of the previous one", 20).await?;
    open_first_board(&pty).await?;
    assert_screen(&pty, "thanks");
    assert_screen_absent(&pty, "Write to the board");
    pty.write(ESC)?;
    wait_screen(&pty, "Enter details", 10).await?;
    close(&world, pty).await
}
