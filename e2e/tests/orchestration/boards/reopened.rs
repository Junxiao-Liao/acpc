use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::{open_store, scalar_count};
use acpc_e2e::fake_acp_spec::{AttachScript, FakeVersion, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, role_paths};
use anyhow::Context;
use serde_json::json;
use uuid::Uuid;

use super::*;

#[tokio::test]
async fn a_reopened_session_keeps_its_board_and_deleting_it_removes_everything()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut lead = lead(
        &world,
        vec![
            call("delegate", json!({"tasks":[member("alpha")]}), "delegated"),
            finish(),
        ],
    );
    lead.capabilities.load = true;
    lead.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    let mut worker = workers(
        &world,
        FakeVersion::V1,
        vec![(
            "alpha",
            vec![script(vec![
                call("post", json!({"text":"port is 4000"}), "posted"),
                text("alpha is done"),
                finish(),
            ])],
        )],
    );
    worker.capabilities.load = true;
    worker.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    let session = run(&world, &lead, &worker, "share it")
        .await
        .session_id()
        .context("session id")?;
    lead.prompts = vec![
        script(vec![
            refused(
                "delegate",
                json!({"tasks":[{"task":"alpha again","resume_handle":"alpha","board":"other"}]}),
                "other_board",
            ),
            call(
                "delegate",
                json!({"tasks":[{"task":"alpha again","resume_handle":"alpha"}]}),
                "resumed",
            ),
            finish(),
        ]),
        script(vec![text("all done"), finish()]),
    ];
    worker.prompts_by_task.clear();
    worker.prompts = vec![script(vec![
        call("read_board", json!({"after":0}), "read_again"),
        text("alpha is done again"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut args = vec!["--resume", session.as_str(), "--prompt", "again"];
    args.extend(WITH_WORKERS);
    let again = world.run(&args, 30).await;
    assert!(again.success(), "{again:?}");
    assert_logs_clean(&["lead", "worker"].map(|role| role_paths(&world, role).0));
    let refusal = answer(&records(&world, "lead"), "other_board");
    assert!(refusal.contains("keeps its board 'facts'"), "{refusal}");
    let read = json_answer(&records(&world, "worker"), "read_again");
    assert_eq!(read["posts"][0]["text"], "port is 4000", "{read}");
    assert_eq!(read["members"], json!(["lead", "alpha"]));

    let store = open_store(&world.data_dir).await?;
    let id = Uuid::parse_str(&session)?;
    let boards = store.boards(id).await?;
    assert_eq!(boards.len(), 1);
    assert_eq!((boards[0].name.as_str(), boards[0].posts), (BOARD, 1));
    let posts = store.read_board(id, BOARD, 0).await?.context("the board")?;
    assert_eq!(posts.posts[0].from, "alpha");
    drop(store);
    let deleted = world.run(&["sessions", "delete", &session], 15).await;
    assert!(deleted.success(), "{deleted:?}");
    for table in ["boards", "board_members", "board_posts"] {
        let left = scalar_count(&world.data_dir, &format!("SELECT COUNT(*) FROM {table}")).await?;
        assert_eq!(left, 0, "{table}");
    }
    Ok(())
}
