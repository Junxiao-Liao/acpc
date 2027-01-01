use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish, text};
use acpc_e2e::orchestration_support::surface::surface_request;
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, prompt_file, read_jsonl, role_paths,
    simple_join_worker, without_final_date,
};
use serde_json::json;

use super::support::{
    OFFERED_LIST, OTHER, SMALL, candidate, delegate, join_and_finish, offered_workers,
    refused_delegate, row, run_lead, save_candidates, script, seed_answering_workers, started,
    started_assignments,
};

#[tokio::test]
async fn one_unknown_candidate_keeps_the_whole_batch_from_starting() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![script(vec![
        refused_delegate(
            json!({"tasks":[
                {"label":"alpha","task":"alpha task","candidate":SMALL},
                {"label":"beta","task":"beta task","candidate":"worker/huge"},
            ]}),
            "unknown",
        ),
        refused_delegate(
            json!({"tasks":[
                {"label":"alpha","task":"alpha task","candidate":SMALL},
                {"label":"beta","task":"beta task"},
            ]}),
            "missing",
        ),
        text("nothing ran"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    seed_answering_workers(&world, &world.path("gate"));
    save_candidates(&world, Vec::new(), offered_workers()).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "nothing ran");
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&lead_records);
    let unknown = row(&rows, "unknown")["text"].as_str().unwrap_or_default();
    assert!(
        unknown.contains("\"worker/huge\" is not an agent") && unknown.contains(OFFERED_LIST),
        "{unknown}"
    );
    let missing = row(&rows, "missing")["text"].as_str().unwrap_or_default();
    assert!(missing.contains(OFFERED_LIST), "{missing}");
    assert!(started_assignments(&world).await?.is_empty());
    for role in ["worker", "other"] {
        assert!(!role_paths(&world, role).2.exists(), "{role} was launched");
    }
    Ok(())
}

#[tokio::test]
async fn a_single_candidate_needs_no_choice() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    std::fs::write(&gate, "open")?;
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            surface_request("tools/list", "tools"),
            refused_delegate(
                json!({"tasks":[{"label":"alpha","task":"alpha task","candidate":SMALL}]}),
                "unknown",
            ),
            delegate(
                json!({"tasks":[{"label":"alpha","task":"alpha task"}]}),
                "alpha",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut other, other_log, _) = orchestration_scenario(&world, "other", FakeVersion::V1, false);
    other.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("other", &other, false);
    save_candidates(&world, Vec::new(), vec![candidate(OTHER, None, 7)]).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log, other_log]);
    assert_eq!(
        started_assignments(&world).await?,
        [started("alpha", "other", None, 1)]
    );

    let rows = read_jsonl(&lead_records);
    let told = row(&rows, "session_new")["system_text"]
        .as_str()
        .unwrap_or_default();
    let role = prompt_file("delegation/lead_flexible.md")
        .replace(
            "{{common_rules}}",
            &prompt_file("delegation/common_rules.md"),
        )
        .replace(
            "{{channel_rules}}",
            &prompt_file("delegation/channel_mcp.md"),
        );
    assert_eq!(
        without_final_date(told)
            .replace(&prompt_file("delegation/no_native_delegation.md"), "")
            .trim(),
        role.trim()
    );
    let schema = row(&rows, "tools")["response"]["result"]["tools"][0]["inputSchema"].to_string();
    assert!(!schema.contains("candidate"), "{schema}");
    assert!(
        !row(&rows, "alpha")["text"]
            .to_string()
            .contains("candidate")
    );
    assert!(!row(&rows, "join").to_string().contains("candidate"));
    Ok(())
}
