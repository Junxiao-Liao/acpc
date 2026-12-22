mod orchestration_support;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{ExtractPromptStep, FakeVersion, PromptScript, Step, finish, text};
use orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, prompt_file,
    read_jsonl, simple_join_worker,
};
use serde_json::json;

fn capture_prompt(marker: &str, kind: &str) -> Vec<Step> {
    vec![
        Step::ExpectPromptContains {
            text: marker.into(),
        },
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/".into(),
            save_as: "payload".into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"payload":"{{var:payload}}"}),
        },
    ]
}

#[tokio::test]
async fn fallback_delegates_asynchronously_and_delivers_one_join() {
    let world = AcpcWorld::new();
    let gate = world.path("worker-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    let mut results = capture_prompt("ACPC SUBAGENT OPERATION RESULTS", "results");
    results.push(Step::WriteFile {
        path: gate.display().to_string(),
        content: "release".into(),
    });
    results.push(finish());
    let mut join = capture_prompt("ACPC SUBAGENT UPDATE", "join");
    join.push(Step::ExpectPromptContains {
        text: prompt_file("delegation/join_next_complete.md")
            .trim()
            .to_owned(),
    });
    join.extend([text("final fallback answer"), finish()]);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: vec![
                text(
                    "```acpc-delegate\n{\"action\":\"delegate\",\"label\":\"helper\",\"task\":\"describe the fixture\"}\n```",
                ),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: results,
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: join,
        },
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "fallback orchestration failed: {}\nlead: {}\nworker: {}",
        completed.stderr,
        std::fs::read_to_string(&lead_log).unwrap_or_default(),
        std::fs::read_to_string(&worker_log).unwrap_or_default()
    );
    assert_eq!(completed.stdout, "final fallback answer");
    let session_id = completed.session_id().expect("logical session ID");
    let events = world.replay_events(&session_id, None).await;
    assert!(!events.is_empty(), "fallback turn was not persisted");
    assert!(
        !events
            .iter()
            .any(|event| event.to_string().contains("```acpc-delegate")),
        "raw delegation directive leaked into canonical history"
    );
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let payloads: Vec<_> = rows
        .iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("results" | "join")))
        .collect();
    assert_eq!(
        payloads.len(),
        2,
        "expected one result and one terminal join: {rows:?}"
    );
    let result = &payloads[0]["payload"][0];
    assert_eq!(payloads[0]["kind"], "results");
    assert_eq!(result["ok"], true);
    let child = &result["result"]["delegated"][0];
    assert_eq!(child["label"], "helper");
    let outcomes = payloads[1]["payload"]["outcomes"]
        .as_array()
        .expect("join outcomes");
    assert_eq!(payloads[1]["kind"], "join");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0]["handle"], child["handle"]);
    assert_eq!(outcomes[0]["status"], "done");
    assert_eq!(outcomes[0]["report"], "describe the fixture answer");
    let worker = read_jsonl(&worker_records);
    assert_eq!(
        worker.iter().filter(|row| row["kind"] == "prompt").count(),
        1
    );
}
