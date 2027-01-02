use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::Duration;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::interactive::wait_for_file;
use anyhow::Context;
use serde_json::json;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use super::*;
use crate::candidates::support::{candidate, save_candidates};

async fn session(client: &HostClient) -> anyhow::Result<String> {
    let created = client
        .create_session(json!({"harness":"lead","workspace":"."}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    Ok(created.body["id"]
        .as_str()
        .context("session id")?
        .to_owned())
}

async fn wait_event(
    client: &HostClient,
    session: &str,
    wanted: impl Fn(&Value) -> bool,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + LONGEST_WAIT;
    loop {
        let page = client.events(session, Some(0)).await?;
        let events = page.body.as_array().context("event list")?;
        if events.iter().any(&wanted) {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "not seen: {page:?}");
        sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn the_host_reads_boards_and_takes_posts_of_the_user() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [started, posted] = signals(&world, ["started", "posted"]);
    let first = vec![
        call("delegate", json!({"tasks":[member("alpha")]}), "delegated"),
        finish(),
    ];
    let alpha = script(vec![
        call("post", json!({"text":"port is 4000"}), "posted"),
        mark(&started),
        wait(&posted),
        text("alpha is done"),
        finish(),
    ]);
    let worker = workers(&world, FakeVersion::V1, vec![("alpha", vec![alpha])]);
    world.seed_fake_harness_as("lead", &lead(&world, first), true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let (mut host, client, _) = launch_host(&world, true).await?;
    let id = session(&client).await?;
    let boards = format!("/api/sessions/{id}/boards");
    let posts = format!("{boards}/{BOARD}/posts");

    let none = client.get(&boards).await?;
    assert_eq!((none.status, &none.body), (200, &json!([])), "{none:?}");
    let nowhere = format!("/api/sessions/{}/boards", Uuid::new_v4());
    let unknown = client.get(&nowhere).await?;
    assert_eq!(unknown.status, 404, "{unknown:?}");
    let unknown = client.get(&posts).await?;
    assert_eq!(unknown.status, 404, "{unknown:?}");

    let sent = client.submit_prompt(&id, "share it").await?;
    assert_eq!(sent.status, 202, "{sent:?}");
    wait_for_file(&started, 20).await?;
    let listed = client.get(&boards).await?;
    assert_eq!(
        listed.body,
        json!([{"name":BOARD,"members":["lead","alpha"],"posts":1}]),
        "{listed:?}"
    );

    let long = json!({"text":"x".repeat(2049)});
    let refused = client.post_json(&posts, long).await?;
    assert_eq!(refused.status, 409, "{refused:?}");
    assert!(refused.raw.contains("2048"), "{refused:?}");
    let stranger = json!({"text":"hello","to":["nobody"]});
    let refused = client.post_json(&posts, stranger).await?;
    assert_eq!(refused.status, 409, "{refused:?}");
    let answer = client
        .post_json(&posts, json!({"text":"use port 5000","to":["alpha"]}))
        .await?;
    assert_eq!(answer.status, 201, "{answer:?}");
    assert_eq!(answer.body["pushed"], json!(["alpha"]), "{answer:?}");
    wait_event(&client, &id, |event| {
        event["update"]["from"] == "user" && event["update"]["text"] == "use port 5000"
    })
    .await?;
    let later = client.get(&format!("{posts}?after=1")).await?;
    let texts: Vec<_> = later.body["posts"]
        .as_array()
        .context("posts")?
        .iter()
        .map(|post| &post["text"])
        .collect();
    assert_eq!(texts, ["use port 5000"], "{later:?}");

    std::fs::write(&posted, "posted")?;
    wait_event(&client, &id, |event| event["kind"] == "prompt_finished").await?;
    let released = client
        .post_json(&format!("/api/sessions/{id}/release"), json!({}))
        .await?;
    assert!(released.ok(), "{released:?}");
    let kept = client.get(&posts).await?;
    assert_eq!(
        kept.body["posts"].as_array().map(Vec::len),
        Some(2),
        "{kept:?}"
    );
    let closed = client.post_json(&posts, json!({"text":"late"})).await?;
    assert!(!closed.ok(), "{closed:?}");
    host.close_stdin();
    Ok(())
}

#[tokio::test]
async fn the_host_refuses_a_swarm_that_cannot_run() -> anyhow::Result<()> {
    for (has_worker, prompt, reason) in [
        (false, "/swarm find the port", "at least 2 tiers"),
        (true, "/swarm", "Usage: /swarm <task>"),
    ] {
        let world = AcpcWorld::new();
        world.seed_fake_harness_as("lead", &lead(&world, vec![finish()]), true);
        let worker = workers(&world, FakeVersion::V1, Vec::new());
        world.seed_fake_harness_as("worker", &worker, false);
        if has_worker {
            save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
        }
        let (mut host, client, _) = launch_host(&world, true).await?;
        let id = session(&client).await?;
        let refused = client.submit_prompt(&id, prompt).await?;
        assert_eq!(refused.status, 409, "{refused:?}");
        assert!(refused.raw.contains(reason), "{refused:?}");
        let events = client.events(&id, Some(0)).await?;
        assert!(!events.raw.contains("prompt_"), "{events:?}");
        host.close_stdin();
    }
    Ok(())
}
