use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{RpcErrorSpec, Scenario};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::process::wait_for_pid_exit;
use acpc_e2e::resolve_fake_acp_bin;
use anyhow::Context;
use serde_json::{Value, json};
use tokio::time::sleep;

fn listed<'a>(harnesses: &'a Value, id: &str) -> anyhow::Result<&'a Value> {
    harnesses
        .as_array()
        .context("harness list")?
        .iter()
        .find(|harness| harness["id"] == id)
        .with_context(|| format!("harness {id} is missing"))
}

#[tokio::test]
async fn the_host_says_which_harnesses_are_installed_and_which_need_a_sign_in() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    world.seed_fake_harness("present", &Scenario::v1());
    let (_host, client, _token) = launch_host(&world, true).await?;
    let saved = client
        .put_json(
            "/api/harnesses/absent",
            json!({"command":"acpc-harness-that-is-not-installed","args":[],"env":{}}),
        )
        .await?;
    assert!(saved.status < 300, "{saved:?}");

    let harnesses = client.get("/api/harnesses").await?;
    assert_eq!(harnesses.status, 200, "{harnesses:?}");
    assert_eq!(listed(&harnesses.body, "present")?["installed"], true);
    assert_eq!(listed(&harnesses.body, "absent")?["installed"], false);

    for (code, needed) in [(-32000, true), (-32603, false)] {
        let mut scenario = Scenario::v1();
        scenario.session_new_error = Some(RpcErrorSpec {
            code,
            message: "fixture refused the session".into(),
            data: None,
        });
        let probe = client
            .post_json(
                "/api/harnesses/probe",
                json!({"command":resolve_fake_acp_bin(),"env":{"ACPC_FAKE_SCENARIO":scenario.to_json()}}),
            )
            .await?;
        assert_eq!(probe.body["ok"], true, "{probe:?}");
        assert_eq!(probe.body["sign_in_required"], needed, "{probe:?}");
    }
    Ok(())
}

async fn start_login(client: &HostClient, id: &str) -> anyhow::Result<String> {
    let started = client
        .post_json(&format!("/api/harnesses/{id}/login"), json!({}))
        .await?;
    assert_eq!(started.status, 202, "{started:?}");
    let attempt = started.body["attempt_id"].as_str().context("attempt id")?;
    Ok(format!("/api/harnesses/{id}/login/{attempt}"))
}

async fn wait_for_login_state(
    client: &HostClient,
    path: &str,
    expected: &str,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + LONGEST_WAIT;
    loop {
        let login = client.get(path).await?;
        if login.body["status"]["state"] == expected {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "{expected}: {login:?}");
        sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn a_new_sign_in_replaces_only_the_earlier_one_of_the_same_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let first = world.seed_waiting_login("first", &Scenario::v1()).await;
    let second = world.seed_waiting_login("second", &Scenario::v1()).await;
    let (_host, client, _token) = launch_host(&world, true).await?;

    let replaced = start_login(&client, "first").await?;
    let replaced_process = first.take_process_id().await?;
    let untouched = start_login(&client, "second").await?;
    let untouched_process = second.take_process_id().await?;
    let current = start_login(&client, "first").await?;
    let current_process = first.take_process_id().await?;

    assert!(wait_for_pid_exit(replaced_process, 5).await);
    assert_eq!(client.get(&replaced).await?.status, 404);
    for running in [&untouched, &current] {
        let status = client.get(running).await?;
        assert_eq!(status.body["status"]["code"], "ABCD-1234", "{status:?}");
    }

    assert_eq!(client.delete(&current).await?.status, 204);
    assert!(wait_for_pid_exit(current_process, 5).await);
    wait_for_login_state(&client, &current, "failed").await?;
    assert!(acpc_e2e::process_alive(untouched_process));
    Ok(())
}
