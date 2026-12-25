use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, SaveOnStop, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario};
use acpc_e2e::process::CliSession;
use serde_json::json;

use crate::candidates::support::{
    FINAL, ROOT, candidate, delegate, join_and_finish, save_candidates, script,
};

#[tokio::test]
async fn an_answer_is_handed_over_before_the_agent_has_stopped() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let saved = world.path("worker-state.txt");
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(json!({"label":"slow","task":"slow to stop"}), "delegated"),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![text("answered"), finish()])];
    worker.save_on_stop = Some(SaveOnStop {
        file: saved.display().to_string(),
        save_ms: 1_200,
        needs_termination_signal: true,
    });
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "lead"]);
    let mut session = CliSession::spawn_command(command)?;
    session.wait_session_id(10).await?;
    session.send_line(ROOT).await?;
    session.wait_stdout(FINAL, 1, 15).await?;
    assert!(
        !saved.exists(),
        "the answer waited until the agent had stopped"
    );
    assert!(session.wait_exit(15).await?.success());
    assert_eq!(std::fs::read_to_string(&saved)?, "saved");
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}
