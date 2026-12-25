use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, SaveOnStop, Step, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use acpc_e2e::process::CliSession;
use serde_json::{Value, json};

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

fn separate_messages(speaker: &str, count: usize) -> Vec<Step> {
    (0..count)
        .map(|index| {
            message(
                speaker,
                index,
                &format!("{speaker} step {index}. {}", "x".repeat(180)),
            )
        })
        .collect()
}

fn message(speaker: &str, index: usize, text: &str) -> Step {
    Step::Chunks {
        pieces: vec![text.to_owned()],
        message_id: Some(format!("{speaker}-{index}")),
    }
}

#[tokio::test]
async fn an_agent_that_writes_many_messages_hands_over_its_last_ones() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut first_turn = separate_messages("lead", 100);
    first_turn.push(delegate(
        json!({"label":"busy","task":"long work"}),
        "delegated",
    ));
    first_turn.push(finish());
    lead.prompts = vec![script(first_turn), join_and_finish()];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    let mut work = separate_messages("worker", 100);
    work.push(message("worker", 100, "The final report of the worker."));
    work.push(finish());
    worker.prompts = vec![script(work)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;

    let completed = world.prompt("lead", ROOT).await;
    assert!(completed.success(), "{completed:?}");
    assert!(
        completed.stdout.contains("lead step 99"),
        "{}",
        completed.stdout
    );
    assert!(completed.stdout.contains(FINAL), "{}", completed.stdout);

    let rows = read_jsonl(&lead_records);
    let outcome = rows
        .iter()
        .find(|row| row["kind"] == "join")
        .map_or(Value::Null, |row| row["outcomes"][0].clone());
    let report = outcome["report"].as_str().unwrap_or_default();
    assert_eq!(outcome["status"], Value::from("done"), "{outcome}");
    assert!(
        report.ends_with("The final report of the worker."),
        "{report}"
    );
    assert!(report.starts_with("[earlier messages omitted]"), "{report}");
    assert!(report.contains("worker step 99"), "{report}");
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}
