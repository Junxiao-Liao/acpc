use acpc_core::{ConcurrencyLimit, DelegationPolicy, FusionProfile, TierCandidate, TierMode};
use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::host_client::launch_host;
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use serde_json::json;

#[tokio::test]
async fn atomic_harness_rename_preserves_dependents_and_rejects_conflicts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = standard_scenario(&world, FakeVersion::V2);
    world.seed_fake_harness_as("alpha", &scenario, true);
    world.seed_fake_harness_as("beta", &scenario, false);

    let store = db::open_store(&world.data_dir).await?;
    store
        .replace_harness_models(
            "alpha",
            vec![SessionModel {
                id: "alpha-model".into(),
                name: "Alpha Model".into(),
                description: None,
            }],
        )
        .await?;
    store
        .replace_harness_model_effort_options(
            "alpha",
            "alpha-model",
            vec![SessionConfigChoice {
                value: "high".into(),
                name: "High".into(),
                description: None,
                group: None,
            }],
        )
        .await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = TierMode::TwoTier;
    setup.lead_harness = Some("alpha".into());
    setup.worker_candidates = vec![TierCandidate {
        harness_id: "alpha".into(),
        model_id: Some("alpha-model".into()),
        effort: Some("high".into()),
        intelligence: 8,
        note: Some("fast".into()),
    }];
    setup.concurrency_limits = vec![ConcurrencyLimit {
        harness_id: "alpha".into(),
        model_id: Some("alpha-model".into()),
        max_concurrent: 3,
    }];
    store.save_tier_setup(setup, Vec::new(), None).await?;
    store
        .save_profile(&FusionProfile {
            name: "default".into(),
            tier_mode: TierMode::TwoTier,
            lead_harness: "alpha".into(),
            lead_model: Some("alpha-model".into()),
            middle_candidates: Vec::new(),
            worker_candidates: vec![TierCandidate {
                harness_id: "alpha".into(),
                model_id: Some("alpha-model".into()),
                effort: Some("high".into()),
                intelligence: 8,
                note: None,
            }],
            delegation_policy: DelegationPolicy::Flexible,
        })
        .await?;
    drop(store);

    let (mut host, client, _) = launch_host(&world, true).await?;

    let renamed = client
        .post_json(
            "/api/harnesses/alpha/rename",
            json!({
                "id": "alpha-renamed",
                "harness": {
                    "command": "alpha-bin",
                    "args": ["--acp"],
                    "env": {},
                    "login": null,
                    "consumer_subscription": false,
                    "default_model": "alpha-model"
                }
            }),
        )
        .await?;
    assert_eq!(renamed.status, 204, "{renamed:?}");

    let harnesses = client.get("/api/harnesses").await?;
    assert_eq!(harnesses.status, 200, "{harnesses:?}");
    let items = harnesses.body.as_array().expect("harnesses array");
    assert!(items.iter().all(|item| item["id"] != "alpha"), "{items:?}");
    let moved = items
        .iter()
        .find(|item| item["id"] == "alpha-renamed")
        .expect("renamed harness missing");
    assert_eq!(moved["command"], "alpha-bin");
    assert_eq!(moved["models"][0]["id"], "alpha-model", "{moved:?}");
    assert_eq!(
        moved["model_effort_options"]["alpha-model"][0]["value"], "high",
        "{moved:?}"
    );

    let tier_setup = client.get("/api/tier-setup").await?;
    assert_eq!(tier_setup.status, 200, "{tier_setup:?}");
    assert_eq!(
        tier_setup.body["setup"]["lead_harness"], "alpha-renamed",
        "{tier_setup:?}"
    );
    assert_eq!(
        tier_setup.body["setup"]["worker_candidates"][0]["harness_id"], "alpha-renamed",
        "{tier_setup:?}"
    );
    assert_eq!(
        tier_setup.body["setup"]["concurrency_limits"][0]["harness_id"], "alpha-renamed",
        "{tier_setup:?}"
    );
    assert_eq!(
        tier_setup.body["setup"]["concurrency_limits"][0]["max_concurrent"], 3,
        "{tier_setup:?}"
    );

    let profiles = client.get("/api/profiles").await?;
    assert_eq!(profiles.status, 200, "{profiles:?}");
    assert_eq!(
        profiles.body[0]["lead_harness"], "alpha-renamed",
        "{profiles:?}"
    );
    assert_eq!(
        profiles.body[0]["worker_candidates"][0]["harness_id"], "alpha-renamed",
        "{profiles:?}"
    );

    let conflict = client
        .post_json(
            "/api/harnesses/alpha-renamed/rename",
            json!({
                "id": "beta",
                "harness": {
                    "command": "alpha-bin",
                    "args": ["--acp"],
                    "env": {},
                    "login": null,
                    "consumer_subscription": false,
                    "default_model": null
                }
            }),
        )
        .await?;
    assert_eq!(conflict.status, 409, "{conflict:?}");
    assert!(conflict.raw.contains("beta"), "{conflict:?}");

    let missing = client
        .post_json(
            "/api/harnesses/does-not-exist/rename",
            json!({
                "id": "gamma",
                "harness": {
                    "command": "gamma-bin",
                    "args": [],
                    "env": {},
                    "login": null,
                    "consumer_subscription": false,
                    "default_model": null
                }
            }),
        )
        .await?;
    assert_eq!(missing.status, 404, "{missing:?}");

    let after = client.get("/api/harnesses").await?;
    let after_items = after.body.as_array().expect("harnesses array");
    assert!(
        after_items.iter().any(|item| item["id"] == "alpha-renamed"),
        "{after_items:?}"
    );
    assert!(
        after_items.iter().any(|item| item["id"] == "beta"),
        "{after_items:?}"
    );
    assert!(
        after_items.iter().all(|item| item["id"] != "gamma"),
        "{after_items:?}"
    );

    host.close_stdin();
    let stopped = host.wait_exit(15).await?;
    assert!(stopped.success(), "{}", stopped.stderr);
    Ok(())
}
