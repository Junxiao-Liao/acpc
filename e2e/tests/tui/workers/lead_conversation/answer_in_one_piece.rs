use acpc_e2e::fake_acp_spec::FakeVersion;

use super::super::support::*;

#[tokio::test]
async fn the_answer_of_the_lead_stays_whole_while_a_worker_uses_tools() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answer_begun = world.path("answer-begun").display().to_string();
    let tool_used = world.path("tool-used").display().to_string();
    let wait_for = |path: &str| Step::WaitFile {
        path: path.to_owned(),
        timeout_ms: Some(10_000),
    };
    let write = |path: &str| Step::WriteFile {
        path: path.to_owned(),
        content: String::new(),
    };
    let lead_steps = vec![
        delegate("helper", "read the parser"),
        text("Everything is **written"),
        write(&answer_begun),
        wait_for(&tool_used),
        Step::Delay { ms: 500 },
        text(" in one piece** here."),
        finish(),
    ];
    let last_steps = vec![text("lead-final"), finish()];
    let mut lead = lead_scenario(&world, vec![script(lead_steps), script(last_steps)]);
    lead.version = FakeVersion::V1;
    let worker_steps = vec![
        wait_for(&answer_begun),
        worker_tool("running"),
        worker_tool("completed"),
        write(&tool_used),
        text("worker-done"),
        finish(),
    ];
    let worker = worker_scenario(&world, worker_steps);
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
    let arguments = [
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ];
    let pty = spawn_tui(&world, &arguments, COLS)?;
    type_prompt(&pty, "fix the parser").await?;
    wait_screen(&pty, "lead-final", 15).await?;
    let screen = pty.screen_text();
    for shown in [
        "Worker · helper · done",
        "Everything is written in one piece here.",
    ] {
        ensure!(screen.contains(shown), "{shown:?} is missing:\n{screen}");
    }
    exit_success(pty, "lead answer TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
