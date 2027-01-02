use acpc_e2e::fake_acp_spec::FakeVersion;

use super::super::support::*;

#[tokio::test]
async fn the_answer_of_the_lead_stays_whole_while_a_worker_uses_tools() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answer_begun = world.path("answer-begun");
    let work_was_shown = world.path("work-was-shown");
    let lead_steps = vec![
        delegate("helper", "read the parser"),
        text("Everything is **written"),
        Step::WriteFile {
            path: answer_begun.display().to_string(),
            content: String::new(),
        },
        wait_for_gate(&work_was_shown),
        text(" in one piece** here."),
        finish(),
    ];
    let last_steps = vec![text("lead-final"), finish()];
    let mut lead = lead_scenario(&world, vec![script(lead_steps), script(last_steps)]);
    lead.version = FakeVersion::V1;
    let worker_steps = vec![
        wait_for_gate(&answer_begun),
        worker_tool("running"),
        worker_tool("completed"),
        text("worker-done."),
        wait_for_gate(&work_was_shown),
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
    wait_screen(&pty, "worker-done.", 15).await?;
    std::fs::write(&work_was_shown, "")?;
    let screen = wait_for_the_end_with(&pty, "lead-final").await?;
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
