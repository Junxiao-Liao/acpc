use acpc_core::{
    ConcurrencyLimit, FusionProfile, Harness, HarnessDefaults, LocalEventStore, StaleTierSetup,
    TierCandidate, TierMode, TierSetup,
};
use acpc_e2e::{acpc_world::AcpcWorld, db_fixtures as db};
use acpc_protocol::orchestration::Tier;

const BACK_TO_VERSION_5: &str = "
    ALTER TABLE local_settings ADD COLUMN middle_harness_id TEXT;
    ALTER TABLE local_settings ADD COLUMN middle_model_id TEXT;
    ALTER TABLE local_settings ADD COLUMN worker_harness_id TEXT;
    ALTER TABLE local_settings ADD COLUMN worker_model_id TEXT;
    ALTER TABLE fusion_profiles ADD COLUMN middle_harness_id TEXT;
    ALTER TABLE fusion_profiles ADD COLUMN middle_model_id TEXT;
    ALTER TABLE fusion_profiles ADD COLUMN worker_harness_id TEXT;
    ALTER TABLE fusion_profiles ADD COLUMN worker_model_id TEXT;
    DROP TABLE tier_candidates;
    DROP TABLE fusion_profile_candidates;
    DROP TABLE concurrency_limits;
    UPDATE local_settings SET
        tier_mode = 'three_tier', allow_automated_workers = 1, theme = 'dark',
        lead_harness_id = 'alpha', lead_model_id = 'alpha-large',
        middle_harness_id = 'beta', middle_model_id = 'Default',
        worker_harness_id = 'gamma', worker_model_id = 'gamma-old';
    INSERT INTO tier_model_preferences (tier, harness_id, model_id, updated_at_ms)
        VALUES ('worker', 'gamma', 'gamma-chosen', 1);
    INSERT INTO tier_model_effort (tier, harness_id, model_id, thought_level, updated_at_ms)
        VALUES ('worker', 'gamma', 'gamma-chosen', 'high', 1), ('middle', 'beta', '', 'low', 1);
    INSERT INTO fusion_profiles (
        profile_name, tier_mode, lead_harness_id, layering_policy,
        worker_harness_id, worker_model_id
    ) VALUES ('nightly', 'two_tier', 'alpha', 'coordinator', 'gamma', 'gamma-old');
    PRAGMA user_version = 5;
";

async fn store_with_harnesses(world: &AcpcWorld) -> anyhow::Result<LocalEventStore> {
    let store = db::open_store(&world.data_dir).await?;
    for id in ["alpha", "beta", "gamma"] {
        let harness: Harness = serde_json::from_value(serde_json::json!({
            "command": "/bin/true",
            "default_model": format!("{id}-default"),
        }))?;
        store.upsert_harness(id, &harness).await?;
    }
    Ok(store)
}

fn candidate(
    harness_id: &str,
    model: &str,
    effort: Option<&str>,
    intelligence: u8,
) -> TierCandidate {
    TierCandidate {
        intelligence,
        ..TierCandidate::new(harness_id)
            .with_model(Some(model.to_owned()))
            .with_effort(effort.map(str::to_owned))
    }
}

fn limit(harness_id: &str, model_id: Option<&str>, max_concurrent: u32) -> ConcurrencyLimit {
    ConcurrencyLimit {
        harness_id: harness_id.to_owned(),
        model_id: model_id.map(str::to_owned),
        max_concurrent,
    }
}

fn setup_with_candidates() -> TierSetup {
    TierSetup {
        tier_mode: TierMode::TwoTier,
        lead_harness: Some("alpha".to_owned()),
        lead_model: Some("alpha-large".to_owned()),
        lead_effort: Some("high".to_owned()),
        middle_candidates: Vec::new(),
        worker_candidates: vec![
            candidate("gamma", "gamma-small", None, 3),
            candidate("gamma", "gamma-large", Some("high"), 9),
            TierCandidate {
                note: Some("use for exploration".to_owned()),
                ..candidate("beta", "beta-large", None, 9)
            },
        ],
        concurrency_limits: vec![
            limit("gamma", None, 4),
            limit("gamma", Some("gamma-large"), 1),
        ],
        delegation_policy: acpc_core::DelegationPolicy::Coordinator,
        delegation_timeout_secs: 900,
        delegation_include_session_brief: false,
        allow_automated_workers: true,
    }
}

#[tokio::test]
async fn version_5_tiers_become_one_candidate_each() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    drop(store_with_harnesses(&world).await?);
    let connection = db::connect(&world.data_dir).await?;
    connection.execute_batch(BACK_TO_VERSION_5).await?;
    drop(connection);

    let store = db::open_store(&world.data_dir).await?;
    let settings = store.load_settings().await?;
    assert_eq!(settings.tier_mode, TierMode::ThreeTier);
    assert_eq!(settings.lead_model.as_deref(), Some("alpha-large"));
    assert_eq!(settings.theme, "dark");
    assert_eq!(
        settings.middle_candidates,
        [TierCandidate::new("beta").with_effort(Some("low".to_owned()))],
        "a stored model named default means the default of the harness"
    );
    assert_eq!(
        settings.worker_candidates,
        [candidate("gamma", "gamma-chosen", Some("high"), 5)],
        "the remembered model was in effect, not the one in the settings row"
    );
    let profiles = store.list_profiles().await?;
    assert_eq!(profiles.len(), 1);
    assert_eq!(
        profiles[0].worker_candidates,
        [candidate("gamma", "gamma-old", None, 5)]
    );
    assert!(profiles[0].middle_candidates.is_empty());
    drop(store);

    assert_eq!(db::user_version(&world.data_dir).await?, 15);
    for table in ["local_settings", "fusion_profiles"] {
        let columns = db::table_columns(&world.data_dir, table).await?;
        assert!(
            !columns.iter().any(|column| column.starts_with("worker_")),
            "{table} still has its own copy of the worker: {columns:?}"
        );
    }
    let tables = db::table_names(&world.data_dir).await?;
    assert!(
        !tables.iter().any(|table| table.ends_with("_v5")),
        "{tables:?}"
    );
    Ok(())
}

#[tokio::test]
async fn tier_setup_is_saved_whole_and_survives_reopening() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = store_with_harnesses(&world).await?;
    let defaults = vec![HarnessDefaults {
        harness_id: "beta".to_owned(),
        model_id: Some("beta-large".to_owned()),
        effort: Some("medium".to_owned()),
    }];
    store
        .save_tier_setup(setup_with_candidates(), defaults, None)
        .await?;
    drop(store);

    let store = db::open_store(&world.data_dir).await?;
    assert_eq!(store.load_tier_setup().await?, setup_with_candidates());
    assert_eq!(
        store.list_harnesses().await?["beta"].default_model(),
        Some("beta-large")
    );
    assert_eq!(
        store
            .get_model_effort("beta", "beta-large")
            .await?
            .as_deref(),
        Some("medium")
    );

    let solo = TierSetup {
        tier_mode: TierMode::Solo,
        lead_effort: None,
        ..setup_with_candidates()
    };
    store
        .save_tier_setup(solo.clone(), Vec::new(), None)
        .await?;
    assert_eq!(store.load_tier_setup().await?, solo);
    Ok(())
}

#[tokio::test]
async fn refused_tier_setup_changes_nothing() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = store_with_harnesses(&world).await?;
    store
        .save_tier_setup(setup_with_candidates(), Vec::new(), None)
        .await?;
    let with_workers = |worker_candidates| TierSetup {
        lead_harness: Some("beta".to_owned()),
        worker_candidates,
        ..setup_with_candidates()
    };
    let with_limits = |concurrency_limits| TierSetup {
        lead_harness: Some("beta".to_owned()),
        concurrency_limits,
        ..setup_with_candidates()
    };
    let twice = candidate("gamma", "gamma-large", None, 4);
    for (setup, expected) in [
        (
            with_workers(vec![candidate("gamma", "gamma-large", None, 11)]),
            "between 1 and 10",
        ),
        (
            with_workers(vec![twice.clone(), twice]),
            "gamma/gamma-large",
        ),
        (
            with_workers(vec![candidate("missing", "model", None, 5)]),
            "missing",
        ),
        (with_limits(vec![limit("gamma", None, 0)]), "gamma"),
        (with_limits(vec![limit("missing", None, 2)]), "missing"),
    ] {
        let error = store
            .save_tier_setup(setup, Vec::new(), None)
            .await
            .expect_err("invalid setup was saved")
            .to_string();
        assert!(error.contains(expected), "{error}");
        assert_eq!(store.load_tier_setup().await?, setup_with_candidates());
    }
    Ok(())
}

#[tokio::test]
async fn tier_setup_based_on_an_old_revision_is_refused() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = store_with_harnesses(&world).await?;
    let opened = store.load_tier_setup().await?.revision()?;
    let saved_elsewhere = db::open_store(&world.data_dir).await?;
    saved_elsewhere
        .save_tier_setup(setup_with_candidates(), Vec::new(), Some(opened.clone()))
        .await?;
    let error = store
        .save_tier_setup(setup_with_candidates(), Vec::new(), Some(opened))
        .await
        .expect_err("a stale setup overwrote a newer one");
    assert!(error.is::<StaleTierSetup>(), "{error:#}");
    let current = setup_with_candidates().revision()?;
    store
        .save_tier_setup(setup_with_candidates(), Vec::new(), Some(current))
        .await?;
    Ok(())
}

#[tokio::test]
async fn deleting_a_harness_removes_its_candidates_and_limits() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = store_with_harnesses(&world).await?;
    store
        .save_tier_setup(setup_with_candidates(), Vec::new(), None)
        .await?;
    store
        .save_profile(&FusionProfile {
            name: "mixed".to_owned(),
            tier_mode: TierMode::TwoTier,
            lead_harness: "alpha".to_owned(),
            lead_model: None,
            middle_candidates: Vec::new(),
            worker_candidates: setup_with_candidates().worker_candidates,
            delegation_policy: acpc_core::DelegationPolicy::Flexible,
        })
        .await?;
    assert!(store.delete_harness("gamma").await?);
    let settings = store.load_settings().await?;
    let left = setup_with_candidates().worker_candidates.split_off(2);
    assert_eq!(settings.worker_candidates, left);
    assert!(settings.concurrency_limits.is_empty());
    assert_eq!(store.list_profiles().await?[0].worker_candidates, left);
    Ok(())
}

#[tokio::test]
async fn single_model_change_updates_only_a_sole_candidate() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = store_with_harnesses(&world).await?;
    store
        .set_tier_model_effort(Tier::Worker, "gamma", "gamma-large", "high")
        .await?;
    let single = TierSetup {
        worker_candidates: vec![candidate("gamma", "gamma-small", None, 7)],
        ..setup_with_candidates()
    };
    store.save_tier_setup(single, Vec::new(), None).await?;
    store
        .set_tier_preferences(Tier::Worker, "gamma", Some("gamma-large"), None, None)
        .await?;
    assert_eq!(
        store.load_settings().await?.worker_candidates,
        [candidate("gamma", "gamma-large", Some("high"), 7)],
        "the remembered effort of the model and the intelligence are kept"
    );
    store
        .set_tier_model_effort(Tier::Worker, "gamma", "gamma-large", "low")
        .await?;
    assert_eq!(
        store.load_settings().await?.worker_candidates,
        [candidate("gamma", "gamma-large", Some("low"), 7)]
    );

    store
        .save_tier_setup(setup_with_candidates(), Vec::new(), None)
        .await?;
    store
        .set_tier_preferences(Tier::Worker, "gamma", Some("gamma-other"), None, None)
        .await?;
    assert_eq!(
        store.load_settings().await?.worker_candidates,
        setup_with_candidates().worker_candidates
    );
    Ok(())
}

#[tokio::test]
async fn an_upgrade_that_fails_halfway_leaves_the_old_database() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    drop(store_with_harnesses(&world).await?);
    let connection = db::connect(&world.data_dir).await?;
    connection.execute_batch(BACK_TO_VERSION_5).await?;
    connection
        .execute_batch("CREATE TABLE fusion_profiles_v5 (occupied INTEGER)")
        .await?;
    drop(connection);

    let refused = world.run(&["harness", "list"], 15).await;
    assert!(!refused.success(), "{}", refused.stdout);
    assert_eq!(db::user_version(&world.data_dir).await?, 5);
    let settings = db::table_columns(&world.data_dir, "local_settings").await?;
    assert!(settings.contains(&"worker_harness_id".to_owned()));
    let tables = db::table_names(&world.data_dir).await?;
    for table in ["tier_candidates", "local_settings_v5"] {
        assert!(!tables.contains(&table.to_owned()), "{tables:?}");
    }

    let connection = db::connect(&world.data_dir).await?;
    connection
        .execute_batch("DROP TABLE fusion_profiles_v5")
        .await?;
    drop(connection);
    let store = db::open_store(&world.data_dir).await?;
    assert_eq!(
        store.load_settings().await?.worker_candidates,
        [candidate("gamma", "gamma-chosen", Some("high"), 5)]
    );
    assert_eq!(store.list_profiles().await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn an_upgrade_survives_references_to_harnesses_that_are_gone() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    drop(store_with_harnesses(&world).await?);
    let connection = db::connect(&world.data_dir).await?;
    connection.execute_batch(BACK_TO_VERSION_5).await?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             DELETE FROM harnesses WHERE harness_id = 'alpha';
             DELETE FROM harnesses WHERE harness_id = 'gamma';",
        )
        .await?;
    drop(connection);
    let store = db::open_store(&world.data_dir).await?;
    let settings = store.load_settings().await?;
    assert!(settings.worker_candidates.is_empty());
    assert_eq!(
        settings.middle_candidates,
        [TierCandidate::new("beta").with_effort(Some("low".to_owned()))]
    );
    assert_eq!(settings.lead_harness, None);
    assert_eq!(settings.theme, "dark");
    assert!(store.list_profiles().await?.is_empty());
    Ok(())
}
