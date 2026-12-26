use super::support::*;

const HOME: &[u8] = b"\x1b[H";
const END: &[u8] = b"\x1b[F";

fn steps_of_a_talkative_worker() -> impl Iterator<Item = Step> {
    (0..100).map(|index| text(format!("I read file {index}. {}\n", "x".repeat(60))))
}

#[tokio::test]
async fn the_whole_text_of_a_talkative_worker_is_shown_and_shown_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-worker");
    let lead = lead_scenario(&world, lead_scripts_single("read all files", "lead-final"));
    let worker = worker_scenario(
        &world,
        steps_of_a_talkative_worker()
            .chain([
                text("I look at the last file."),
                Step::WaitFile {
                    path: release.display().to_string(),
                    timeout_ms: Some(20_000),
                },
                text(" THE-RESULT"),
                finish(),
            ])
            .collect(),
    );
    seed_harnesses(&world, &[("lead", &lead, true), ("worker", &worker, false)]);
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &["--worker", "worker", "--allow-automated-workers"],
        COLS,
    )?;
    type_prompt(&pty, "go").await?;
    wait_screen(&pty, "I look at the last file.", 15).await?;
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Activity", 5).await?;
    pty.write(END)?;
    wait_screen(&pty, "I look at the last file.", 5).await?;

    std::fs::write(&release, "release")?;
    wait_screen(&pty, "THE-RESULT", 10).await?;
    pty.write(END)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert_eq!(screen.matches("THE-RESULT").count(), 1, "{screen}");
    pty.write(HOME)?;
    wait_screen(&pty, "I read file 0.", 5).await?;
    exit_success(pty, "talkative worker").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
