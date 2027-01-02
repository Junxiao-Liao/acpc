use std::path::PathBuf;
use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, Completed, run_capture};
use acpc_e2e::db_fixtures::{connect_to, log_database, logged_errors};
use acpc_e2e::fake_acp_spec::{PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::HostClient;
use acpc_e2e::sqlite::Connection;
use acpc_e2e::waiting::wait_until;
use serde_json::{Value, json};

mod contents;
#[cfg(unix)]
mod cpu_profiles;
mod limits;
mod outside_readers;
mod trouble;
mod when_written;

const BROKEN: &str = "broken";
const WORKING: &str = "working";

fn world_with_harnesses() -> AcpcWorld {
    let world = AcpcWorld::new();
    let mut broken = Scenario::v1();
    broken.startup = vec![Step::Exit { code: 7 }];
    world.seed_fake_harness_as(BROKEN, &broken, false);
    world.seed_fake_harness_as(WORKING, &answering(vec![text("an answer"), finish()]), true);
    world
}

fn answering(steps: Vec<Step>) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }];
    scenario
}

async fn fail_once(world: &AcpcWorld) -> Completed {
    let completed = world.prompt(BROKEN, "a question").await;
    assert_failed(&completed);
    completed
}

fn assert_failed(completed: &Completed) {
    assert_eq!(completed.code, Some(1), "{completed:?}");
    assert!(
        !completed.stderr.contains("log.db"),
        "the person is told about the log: {completed:?}"
    );
}

async fn fail_in_host(client: &HostClient) -> anyhow::Result<()> {
    let refused = client
        .create_session(json!({"harness": BROKEN, "workspace": "."}))
        .await?;
    assert!(!refused.ok(), "the broken harness started: {}", refused.raw);
    Ok(())
}

fn database(world: &AcpcWorld) -> PathBuf {
    log_database(&world.data_dir)
}

async fn open_log(world: &AcpcWorld) -> anyhow::Result<Connection> {
    connect_to(&database(world)).await
}

async fn number(log: &Connection, query: &str) -> anyhow::Result<i64> {
    log.query(query, ())
        .await?
        .next()
        .map_or(Ok(0), |row| row.get(0))
}

fn exits(errors: &[Value]) -> Vec<&Value> {
    errors
        .iter()
        .filter(|error| error["event"] == "unexpected_exit")
        .collect()
}

async fn wait_for_exits(world: &AcpcWorld, times: i64) -> anyhow::Result<Vec<Value>> {
    wait_until("the logged exits", async || {
        let seen = logged_errors(&world.data_dir).await?;
        let counted: i64 = exits(&seen)
            .iter()
            .filter_map(|error| error["times"].as_i64())
            .sum();
        anyhow::ensure!(counted == times, "{counted} of {times} exits: {seen:?}");
        Ok(seen)
    })
    .await
}
