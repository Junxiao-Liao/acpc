use acpc_core::TierCandidate;
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish, text};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, without_final_date,
};

use super::support::{
    candidate, offered_workers, row, run_lead, save_candidates, script, seed_answering_workers,
};

const NOTE: &str = "use for exploration";

fn with_note(candidate: TierCandidate) -> TierCandidate {
    TierCandidate {
        note: Some(format!("  use for\n{}  ", "exploration")),
        ..candidate
    }
}

async fn told_with(workers: Vec<TierCandidate>) -> anyhow::Result<String> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![script(vec![text("nothing ran"), finish()])];
    world.seed_fake_harness_as("lead", &lead, true);
    seed_answering_workers(&world, &world.path("unused-gate"));
    save_candidates(&world, Vec::new(), workers).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&lead_records);
    let told = row(&rows, "session_new")["system_text"].as_str();
    Ok(told.unwrap_or_default().to_owned())
}

#[tokio::test]
async fn the_lead_reads_the_note_beside_each_of_several_candidates() -> anyhow::Result<()> {
    let mut workers = offered_workers();
    workers[0] = with_note(workers[0].clone());
    let told = told_with(workers).await?;
    let list = format!(
        "- worker/small (intelligence 3): {NOTE}\n- other (intelligence 5)\n- worker/large (intelligence 9)"
    );
    assert!(told.contains(&list), "{told}");
    assert!(
        told.contains("Follow it before you go by intelligence"),
        "{told}"
    );
    Ok(())
}

#[tokio::test]
async fn the_lead_reads_the_note_of_a_sole_candidate() -> anyhow::Result<()> {
    let sole = candidate("worker", None, 5);
    let told = told_with(vec![with_note(sole.clone())]).await?;
    let told_without_note = told_with(vec![sole]).await?;
    let added = without_final_date(&told)
        .strip_prefix(without_final_date(&told_without_note))
        .unwrap_or_default();
    assert_eq!(
        added.trim(),
        format!("The note of the user about the agent that runs your assignments: {NOTE}"),
        "{told}"
    );
    Ok(())
}
