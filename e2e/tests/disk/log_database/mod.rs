use std::path::PathBuf;
use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, Completed};
use acpc_e2e::db_fixtures::{connect_to, log_database, logged_errors};
use acpc_e2e::fake_acp_spec::{PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::HostClient;
use acpc_e2e::sqlite::Connection;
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
    assert_eq!(completed.code, Some(1), "{completed:?}");
    assert!(
        !completed.stderr.contains("log.db"),
        "the person is told about the log: {completed:?}"
    );
    completed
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
    let mut seen = Vec::new();
    for _ in 0..100 {
        seen = logged_errors(&world.data_dir).await?;
        let counted: i64 = exits(&seen)
            .iter()
            .filter_map(|error| error["times"].as_i64())
            .sum();
        if counted == times {
            return Ok(seen);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    anyhow::bail!("{times} exits were not logged in 10 s, only: {seen:?}")
}
