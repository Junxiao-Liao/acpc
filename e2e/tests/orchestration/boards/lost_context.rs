use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, finish, text};
use anyhow::Context;
use serde_json::{Value, json};

use super::*;

const READ_AGAIN: &str = "read the board with `after` 0";
const PUSHED: &str = "port is 4000";

fn done(world: &AcpcWorld) -> PromptScript {
    let [done] = signals(world, ["done"]);
    script(vec![
        call("read_board", json!({}), "nothing_new"),
        mark(&done),
        text("beta is done"),
        finish(),
    ])
}

async fn told_after_a_post(
    world: &AcpcWorld,
    beta: Vec<PromptScript>,
    elsewhere: Option<PromptScript>,
) -> Vec<Value> {
    let [started, posted, done] = signals(world, ["started", "posted", "done"]);
    let alpha = script(vec![
        wait(&started),
        call("post", json!({"text":PUSHED,"to":["beta"]}), "pushed"),
        mark(&posted),
        wait(&done),
        text("alpha is done"),
        finish(),
    ]);
    let mut worker = workers(
        world,
        FakeVersion::V1,
        vec![("alpha", vec![alpha]), ("beta", beta)],
    );
    worker.controls.available_commands =
        vec![json!({"name":"compact","description":"Compact the context"})];
    if let Some(elsewhere) = elsewhere {
        worker.prompts = vec![elsewhere];
    }
    let first = vec![
        call(
            "delegate",
            json!({"tasks":[member("alpha"), member("beta")]}),
            "delegated",
        ),
        finish(),
    ];
    run(world, &lead(world, first), &worker, "share it").await;
    records(world, "worker")
}

fn assert_told_once(rows: &[Value]) -> anyhow::Result<()> {
    assert!(json_answer(rows, "nothing_new")["posts"].is_null());
    let prompts = prompts(rows);
    let reminded: Vec<_> = prompts
        .iter()
        .filter(|prompt| prompt.contains(READ_AGAIN))
        .collect();
    assert_eq!(reminded.len(), 1, "{prompts:#?}");
    let with_the_post = prompts.iter().filter(|prompt| prompt.contains(PUSHED));
    assert_eq!(with_the_post.count(), 1, "{prompts:#?}");
    let last = prompts.last().context("prompts")?;
    assert!(
        last.contains(PUSHED) && last.contains(READ_AGAIN),
        "{prompts:#?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_compacted_member_gets_the_waiting_post_and_is_told_to_read_again() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let usage = |used| Step::Usage {
        used,
        size: 100,
        cost: None,
    };
    let beta = vec![
        script(vec![
            mark(&started),
            wait(&posted),
            text("half of it"),
            usage(90),
            finish(),
        ]),
        PromptScript {
            expect_text: Some("/compact".into()),
            ..script(vec![usage(20), finish()])
        },
        done(&world),
    ];
    let rows = told_after_a_post(&world, beta, None).await;
    assert_told_once(&rows)
}

#[tokio::test]
async fn a_member_in_a_new_session_gets_the_waiting_post_and_is_told_to_read_again()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let beta = vec![script(vec![
        mark(&started),
        wait(&posted),
        text("half of it"),
        Step::Exit { code: 9 },
    ])];
    let elsewhere = done(&world);
    let rows = told_after_a_post(&world, beta, Some(elsewhere)).await;
    assert_told_once(&rows)
}
