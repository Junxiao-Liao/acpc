use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{RpcErrorSpec, Scenario};
use acpc_e2e::host_client::launch_host;
use acpc_e2e::resolve_fake_acp_bin;
use anyhow::Context;
use serde_json::{Value, json};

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
