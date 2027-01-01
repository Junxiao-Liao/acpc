use super::support::*;

#[tokio::test]
async fn swarm_is_offered_filled_in_and_asks_for_a_task() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_swarm(&world, vec![("alpha", vec![text("done"), finish()])]);
    let pty = open_tui(&world, (60, 20), &WITH_WORKERS).await?;
    pty.write_str("/sw")?;
    wait_screen(&pty, "/swarm <task>", 10).await?;
    assert_screen(&pty, "Give a task to workers that share a board");
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["Tab complete"], 10).await?;
    assert_screen(&pty, "▸ /swarm");
    pty.write(ENTER)?;
    wait_screen(&pty, "Usage: /swarm <task>", 10).await?;
    assert_screen(&pty, "▸ /swarm");
    send(&pty, "find the port").await?;
    wait_screen(&pty, "› /swarm find the port", 10).await?;
    wait_screen(&pty, "All done.", 20).await?;
    let mut visible = pty.screen_text().contains("Swarm · 1 worker · 0 posts");
    for _ in 0..10 {
        if visible {
            break;
        }
        pty.write(b"\x1b[5~")?;
        settle(100).await;
        visible = pty.screen_text().contains("Swarm · 1 worker · 0 posts");
    }
    assert!(
        visible,
        "missing Swarm · 1 worker · 0 posts:\n{}",
        pty.screen_text()
    );
    close(&world, pty).await
}

#[tokio::test]
async fn swarm_without_workers_says_what_to_do_and_keeps_the_task() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_swarm(&world, Vec::new());
    let pty = open_tui(&world, (120, 36), &[]).await?;
    send(&pty, "/swarm find the port").await?;
    wait_screen(&pty, "Choose at least 2 tiers with /tiers", 10).await?;
    assert_screen(&pty, "▸ /swarm find the port");
    assert_screen_absent(&pty, "› /swarm");
    close(&world, pty).await
}

#[tokio::test]
async fn help_and_plain_mode_name_the_swarm() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let steps = vec![post("port is 4000", &[]), text("done"), finish()];
    seed_swarm(&world, vec![("alpha", steps)]);
    let pty = open_tui(&world, (120, 40), &[]).await?;
    send(&pty, "/help").await?;
    wait_screen(&pty, "acpc › Help", 10).await?;
    assert_screen(
        &pty,
        "/swarm           Give a task to workers that share a board",
    );
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["acpc › Help"], 10).await?;
    close(&world, pty).await?;
    let completed = world
        .prompt_extra("lead", "/swarm find the port", &WITH_WORKERS)
        .await;
    assert!(completed.success(), "{completed:?}");
    let announced = completed.stderr.matches("Swarm: its workers share a board");
    assert_eq!(announced.count(), 1, "{completed:?}");
    Ok(())
}
