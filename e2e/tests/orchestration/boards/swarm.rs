use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish, text};
use anyhow::Context;
use serde_json::json;

use super::*;

#[tokio::test]
async fn swarm_opens_a_board_that_every_worker_joins() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let first = vec![
        call(
            "delegate",
            json!({"tasks":[
                {"label":"alpha","task":"alpha task"},
                {"label":"beta","task":"beta task"},
            ]}),
            "delegated",
        ),
        finish(),
    ];
    let reads = |name: &str| {
        script(vec![
            call("read_board", json!({}), name),
            text("done"),
            finish(),
        ])
    };
    let scripts = vec![
        ("alpha", vec![reads("alpha")]),
        ("beta", vec![reads("beta")]),
    ];
    let worker = workers(&world, FakeVersion::V1, scripts);
    let completed = run(
        &world,
        &lead(&world, first),
        &worker,
        "/swarm find the port",
    )
    .await;
    let rows = records(&world, "worker");
    for name in ["alpha", "beta"] {
        assert_eq!(
            json_answer(&rows, name)["members"],
            json!(["lead", "alpha", "beta"])
        );
    }
    let lead_rows = records(&world, "lead");
    let prompt = prompts(&lead_rows)[0];
    assert!(prompt.contains("find the port"), "{prompt}");
    assert!(prompt.contains("board `swarm`"), "{prompt}");
    assert!(!prompt.contains("/swarm"), "{prompt}");
    let session = completed.session_id().context("session id")?;
    let events = world.replay_events(&session, None).await;
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "prompt_submitted"
                && event["text"] == "/swarm find the port"),
        "{events:#?}"
    );
    let opened = events
        .iter()
        .any(|event| event["update"]["part"] == "opened" && event["update"]["board"] == "swarm");
    assert!(opened, "{events:#?}");
    let delegated = json_answer(&lead_rows, "delegated");
    assert!(delegated["note"].is_null(), "{delegated}");
    Ok(())
}

#[tokio::test]
async fn swarm_says_that_it_needs_two_tiers_and_a_task() {
    for (tiers, prompt, reason) in [
        (&[][..], "/swarm find the port", "at least 2 tiers"),
        (&WITH_WORKERS[..], "/swarm", "Usage: /swarm <task>"),
    ] {
        let world = AcpcWorld::new();
        let nothing = script(vec![text("not reached"), finish()]);
        world.seed_fake_harness_as("lead", &lead(&world, vec![finish()]), true);
        let worker = workers(&world, FakeVersion::V1, vec![("alpha", vec![nothing])]);
        world.seed_fake_harness_as("worker", &worker, false);
        let completed = world.prompt_extra("lead", prompt, tiers).await;
        assert!(!completed.success(), "{completed:?}");
        assert!(completed.stderr.contains(reason), "{completed:?}");
        let rows = records(&world, "lead");
        assert!(prompts(&rows).is_empty(), "{rows:#?}");
    }
}
