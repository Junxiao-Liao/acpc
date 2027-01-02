use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::Duration;

use acpc_core::orchestration::open_lead_connection;
use acpc_core::{LiveSession, LocalEventStore, NewSession};
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::{FakeVersion, Step, finish, text};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, role_paths};
use acpc_protocol::events::Event;
use anyhow::Context;
use serde_json::json;
use tokio::time::timeout;
use uuid::Uuid;

use super::*;
use crate::candidates::support::{candidate, save_candidates};

#[tokio::test]
async fn the_lead_reads_and_posts_with_a_message_to_the_board() {
    let world = AcpcWorld::new();
    let [posted, answered] = signals(&world, ["posted", "answered"]);
    let to_board = |message: &str| json!({"handle":"board:facts","message":message});
    let first = vec![
        refused("message_subagent", to_board("too early"), "too_early"),
        call("delegate", json!({"tasks":[member("alpha")]}), "delegated"),
        wait(&posted),
        call("message_subagent", to_board("use port 5000"), "messaged"),
        mark(&answered),
        finish(),
    ];
    let alpha = script(vec![
        call("post", json!({"text":"port is 4000"}), "posted"),
        mark(&posted),
        wait(&answered),
        call("read_board", json!({}), "read"),
        call("post", json!({"text":"noted"}), "noted"),
        call(
            "post",
            json!({"text":"port changed","to":["lead"]}),
            "to_lead",
        ),
        text("alpha is done"),
        finish(),
    ]);
    let worker = workers(&world, FakeVersion::V1, vec![("alpha", vec![alpha])]);
    run(&world, &lead(&world, first), &worker, "share it").await;
    let lead_rows = records(&world, "lead");
    let refusal = answer(&lead_rows, "too_early");
    assert!(refusal.contains("unknown board 'facts'"), "{refusal}");
    let messaged = json_answer(&lead_rows, "messaged");
    assert_eq!(messaged["status"], "delivered", "{messaged}");
    assert_eq!(messaged["posts"][0]["text"], "port is 4000", "{messaged}");
    let rows = records(&world, "worker");
    let read = json_answer(&rows, "read");
    assert_eq!(read["posts"][0]["from"], "lead", "{read}");
    assert_eq!(read["posts"][0]["text"], "use port 5000", "{read}");
    assert_eq!(
        json_answer(&rows, "to_lead"),
        json!({"number":4,"pushed":["lead"]})
    );
    let told = prompts(&lead_rows);
    let with_the_post: Vec<_> = told
        .iter()
        .filter(|prompt| prompt.contains("port changed"))
        .collect();
    assert_eq!(with_the_post.len(), 1, "{told:#?}");
    assert!(with_the_post[0].contains(r#""unread":1"#), "{told:#?}");
}

async fn live_session(
    world: &AcpcWorld,
    store: &LocalEventStore,
) -> anyhow::Result<(LiveSession, Uuid)> {
    let settings = store.load_settings().await?;
    let orchestration = settings.active_orchestration();
    let registry = store.load_registry().await?;
    let harness = registry.harness("lead")?;
    let workspace = world.workspace.clone();
    let cwd = workspace.display().to_string();
    let id = Uuid::new_v4();
    let lease = store.try_claim(id).await?.context("session lease")?;
    let (connection, delegation) =
        open_lead_connection(&registry, harness, &workspace, orchestration.as_ref(), true).await?;
    let session = connection
        .new_session(NewSession {
            delegation,
            ..NewSession::in_directory(&cwd)
        })
        .await?;
    store.create(id, &cwd).await?;
    let bound = Event::HarnessBound {
        harness_id: "lead".to_owned(),
        native_session_id: session.native_id.clone(),
        cwd: Some(cwd),
        model_id: None,
        context_owed: None,
    };
    store.append(id, bound).await?;
    let live = LiveSession::start(session, store.clone(), id, lease, workspace);
    Ok((live, id))
}

async fn finish_turn(live: &LiveSession) -> anyhow::Result<()> {
    timeout(LONGEST_WAIT, async {
        while !live.is_idle().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("the turn did not end")
}

#[tokio::test]
async fn a_person_reads_the_board_and_a_post_to_a_member_is_pushed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let first = vec![
        call("delegate", json!({"tasks":[member("alpha")]}), "delegated"),
        finish(),
    ];
    let alpha = vec![
        script(vec![
            call("post", json!({"text":"port is 4000"}), "posted"),
            mark(&started),
            wait(&posted),
            text("alpha is done"),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "Post of the user on your board:".into(),
            },
            Step::ExpectPromptContains {
                text: "use port 5000".into(),
            },
            text("alpha obeyed"),
            finish(),
        ]),
    ];
    let worker = workers(&world, FakeVersion::V1, vec![("alpha", alpha)]);
    world.seed_fake_harness_as("lead", &lead(&world, first), true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let store = open_store(&world.data_dir).await?;
    let (live, id) = Box::pin(live_session(&world, &store)).await?;
    live.submit("share it".to_owned()).await?;
    wait_for_file(&started, 20).await?;
    let boards = live.boards().await?;
    assert_eq!(boards.len(), 1, "{boards:?}");
    assert_eq!(boards[0].members, ["lead", "alpha"]);
    let read = live.read_board(BOARD, 0).await?;
    assert_eq!(read.posts[0].text, "port is 4000");
    assert!(live.read_board("other", 0).await.is_err());
    let refused = live
        .post_to_board(BOARD, "x".repeat(2049), Vec::new())
        .await
        .expect_err("a long post is refused");
    assert!(refused.to_string().contains("2048"), "{refused:#}");
    let answer = live
        .post_to_board(BOARD, "use port 5000".into(), vec!["alpha".into()])
        .await?;
    assert_eq!(answer.pushed, ["alpha"], "{answer:?}");
    std::fs::write(&posted, "posted")?;
    finish_turn(&live).await?;
    live.stop().await;
    assert_logs_clean(&["lead", "worker"].map(|role| role_paths(&world, role).0));
    assert_eq!(prompts(&records(&world, "worker")).len(), 2);
    let events = store.replay(id, 0).await?;
    assert!(
        events.iter().any(|event| matches!(
            &event.event,
            Event::OrchestrationUpdate { update, .. }
                if update["from"] == "user" && update["text"] == "use port 5000"
        )),
        "{events:#?}"
    );
    Ok(())
}

#[tokio::test]
async fn swarm_works_in_a_live_session_only_with_two_tiers() -> anyhow::Result<()> {
    for tiers in [1, 2] {
        let world = AcpcWorld::new();
        let first = vec![finish()];
        let mut lead = lead(&world, first);
        if tiers == 1 {
            lead = orchestration_scenario(&world, "lead", FakeVersion::V2, false).0;
            lead.prompts = vec![script(vec![text("not reached"), finish()])];
        }
        world.seed_fake_harness_as("lead", &lead, true);
        let worker = workers(&world, FakeVersion::V1, Vec::new());
        world.seed_fake_harness_as("worker", &worker, false);
        if tiers == 2 {
            save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
        }
        let store = open_store(&world.data_dir).await?;
        let (live, _) = Box::pin(live_session(&world, &store)).await?;
        let submitted = live.submit("/swarm find the port".to_owned()).await;
        if submitted.is_ok() {
            finish_turn(&live).await?;
        }
        let boards = live.boards().await?;
        live.stop().await;
        let rows = records(&world, "lead");
        if tiers == 2 {
            submitted?;
            assert_eq!(boards[0].name, "swarm");
            assert!(prompts(&rows)[0].contains("board `swarm`"), "{rows:#?}");
        } else {
            assert!(boards.is_empty() && prompts(&rows).is_empty(), "{rows:#?}");
            let refusal = submitted.expect_err("one tier has no workers").to_string();
            assert!(refusal.contains("at least 2 tiers"), "{refusal}");
        }
    }
    Ok(())
}
