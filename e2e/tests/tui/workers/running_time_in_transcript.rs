use super::support::*;

fn running_time(screen: &str) -> Option<String> {
    conversation_part(screen)
        .lines()
        .find(|line| line.contains("Worker · helper"))
        .and_then(|line| line.split_once("running · "))
        .map(|(_, time)| time.trim().to_owned())
        .filter(|time| time.ends_with('s'))
}

#[tokio::test]
async fn a_quiet_running_worker_keeps_its_time_moving() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-worker");
    let lead = lead_scenario(
        &world,
        lead_scripts_single("wait quietly", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: None,
            },
            worker_usage(),
            text("quiet-worker-done"),
            finish(),
        ],
    );
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "start the quiet worker").await?;
    let screen = wait_until_screen(&pty, "a running worker with its time", |screen| {
        running_time(screen).is_some()
    })
    .await?;
    let first = running_time(&screen);
    wait_until_screen(&pty, &format!("a later time than {first:?}"), |screen| {
        running_time(screen).is_some_and(|now| Some(now) != first)
    })
    .await?;
    std::fs::write(&release, "")?;
    wait_screen(&pty, "lead-final: results synthesis", 10).await?;
    exit_success(pty, "quiet worker TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
