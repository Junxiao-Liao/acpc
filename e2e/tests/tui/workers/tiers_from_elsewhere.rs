use super::support::*;

const TWO_TIERS: [&str; 6] = [
    "--mode",
    "2-tier",
    "--worker-candidate",
    "harness=worker",
    "--allow-automated-workers",
    "true",
];

async fn save_tiers(world: &AcpcWorld, choice: &[&str]) -> anyhow::Result<()> {
    let arguments = [&["fusion", "set"], choice].concat();
    let saved = world.run(&arguments, 15).await;
    ensure!(saved.success(), "{}", saved.stderr);
    Ok(())
}

fn started_sessions(world: &AcpcWorld) -> anyhow::Result<Vec<(String, usize)>> {
    let (_, records, _) = role_paths(world, "lead");
    std::fs::read_to_string(records)?
        .lines()
        .map(|line| Ok(serde_json::from_str::<Value>(line)?))
        .filter(|row| {
            row.as_ref().is_ok_and(|row: &Value| {
                matches!(row["kind"].as_str(), Some("session_new" | "session_attach"))
            })
        })
        .map(|row: anyhow::Result<Value>| {
            let row = row?;
            let kind = row["kind"].as_str().unwrap_or_default().to_owned();
            Ok((kind, row["mcp_servers"].as_array().map_or(0, Vec::len)))
        })
        .collect()
}

#[tokio::test]
async fn tiers_chosen_elsewhere_reach_the_open_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut lead = lead_scenario(&world, vec![script(vec![text("I work alone."), finish()])]);
    world.seed_fake_harness_as("lead", &lead, true);
    let worker = worker_scenario(&world, worker_success_steps(0));
    world.seed_fake_harness_as("worker", &worker, false);
    let pty = spawn_tui(&world, &[], COLS)?;
    type_prompt(&pty, "first task").await?;
    wait_screen(&pty, "I work alone.", 10).await?;

    save_tiers(&world, &TWO_TIERS).await?;
    lead.prompts = lead_scripts_single("tidy the build", "lead-final: tidied");
    lead.prompts
        .push(script(vec![text("I am alone again."), finish()]));
    world.write_harness_scenario("lead", &lead);
    type_prompt(&pty, "second task").await?;
    wait_screen(&pty, "lead-final: tidied", 20).await?;
    wait_screen(&pty, "[Workers 1]", 5).await?;

    save_tiers(&world, &["--mode", "1-tier"]).await?;
    type_prompt(&pty, "third task").await?;
    wait_screen(&pty, "I am alone again.", 20).await?;
    settle(500).await;
    assert_screen(&pty, "✓ worker tool  helper");
    assert_screen(&pty, "[Workers 1]");
    assert_screen(&pty, "✓ Worker · helper · tidy the build");
    assert_screen_absent(&pty, "worker unavailable");
    exit_success(pty, "tiers from elsewhere TUI").await?;

    assert_eq!(
        started_sessions(&world)?,
        [
            ("session_new".to_owned(), 0),
            ("session_attach".to_owned(), 1)
        ]
    );
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
