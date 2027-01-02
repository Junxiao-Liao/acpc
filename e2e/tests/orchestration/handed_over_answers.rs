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
    let answer_arrived = world.path("answer-arrived").display().to_string();
    let mut joined = join_and_finish();
    joined.steps.insert(
        0,
        Step::WriteFile {
            path: answer_arrived.clone(),
            content: "arrived".into(),
        },
    );
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"slow","task":"slow to stop"}]}),
                "delegated",
            ),
            finish(),
        ]),
        joined,
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![text("answered"), finish()])];
    worker.save_on_stop = Some(SaveOnStop {
        file: saved.display().to_string(),
        save_ms: 0,
        needs_termination_signal: cfg!(unix),
        only_after_file: Some(answer_arrived),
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
    assert!(session.wait_exit(15).await?.success());
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap_or_default(),
        "saved",
        "the answer waited until the agent had stopped"
    );
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}

fn separate_messages(speaker: &str, count: usize) -> Vec<Step> {
    (0..count)
        .map(|index| {
            message(
                speaker,
                index,
                &format!("{speaker} step {index}. {}", "x".repeat(500)),
            )
        })
        .collect()
}

fn message(speaker: &str, index: usize, text: &str) -> Step {
    Step::Chunks {
        pieces: vec![text.to_owned()],
        message_id: Some(format!("{speaker}-{index}-{}", "i".repeat(400))),
    }
}

async fn output_and_report(
    first_turn: Vec<Step>,
    work: Vec<Step>,
) -> anyhow::Result<(String, String)> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let delegation = [
        delegate(
            json!({"tasks":[{"label":"busy","task":"long work"}]}),
            "delegated",
        ),
        finish(),
    ];
    lead.prompts = vec![
        script(first_turn.into_iter().chain(delegation).collect()),
        join_and_finish(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(work.into_iter().chain([finish()]).collect())];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;

    let completed = world.prompt("lead", ROOT).await;
    assert!(completed.success(), "{completed:?}");
    assert!(completed.stdout.contains(FINAL), "{}", completed.stdout);
    let rows = read_jsonl(&lead_records);
    let outcome = rows
        .iter()
        .find(|row| row["kind"] == "join")
        .map_or(Value::Null, |row| row["outcomes"][0].clone());
    assert_eq!(outcome["status"], Value::from("done"), "{outcome}");
    assert_logs_clean(&[lead_log, worker_log]);
    let report = outcome["report"].as_str().unwrap_or_default().to_owned();
    Ok((completed.stdout, report))
}

#[tokio::test]
async fn an_agent_that_writes_many_messages_hands_over_its_last_ones() -> anyhow::Result<()> {
    let mut work = separate_messages("worker", 100);
    work.push(message("worker", 100, "The final report of the worker."));
    let (output, report) =
        Box::pin(output_and_report(separate_messages("lead", 100), work)).await?;
    assert!(output.contains("lead step 0."), "{output}");
    assert!(output.contains("lead step 99."), "{output}");
    assert!(
        report.ends_with("The final report of the worker."),
        "{report}"
    );
    assert!(report.starts_with("[earlier text omitted]"), "{report}");
    assert!(report.contains("worker step 99"), "{report}");
    Ok(())
}

#[tokio::test]
async fn an_agent_without_message_ids_hands_over_the_end_of_its_text() -> anyhow::Result<()> {
    for step_length in [500, 2_000] {
        let work = (0..100)
            .map(|index| {
                text(format!(
                    "worker step {index}. {}\n",
                    "x".repeat(step_length)
                ))
            })
            .chain([text("The final report of the worker.")])
            .collect();
        let (_, report) = Box::pin(output_and_report(Vec::new(), work)).await?;
        assert!(
            report.ends_with("The final report of the worker."),
            "{report}"
        );
        assert!(report.starts_with("[earlier text omitted]"), "{report}");
        assert_eq!(report.matches("omitted]").count(), 1, "{report}");
        assert!(report.contains("worker step 99."), "{report}");
        assert!(
            (32_000..=32_768).contains(&report.len()),
            "{}",
            report.len()
        );
    }
    Ok(())
}
