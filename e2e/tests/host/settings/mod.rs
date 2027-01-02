use acpc_e2e::waiting::LONGEST_WAIT;
use std::{
    fs,
    path::{Path, PathBuf},
};

use acpc_core::LocalEventStore;
use acpc_e2e::{
    acpc_world::{AcpcWorld, parse_jsonl},
    fake_acp_spec::{
        AttachScript, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, finish, text,
    },
    host_client::{HostClient, HostResponse, launch_host},
};
use anyhow::Context;
use serde_json::{Value, json};

mod while_working;

const MODEL: &str = "fixture-model";
const NATIVE: &str = "host-fixture-session";

fn seed(world: &AcpcWorld) -> anyhow::Result<PathBuf> {
    let project = world.workspace.join("project");
    fs::create_dir(&project)?;
    let mut fixture = Scenario::v1().session(NATIVE);
    fixture.capabilities.load = true;
    fixture.records_file = Some(world.path("fixture.jsonl").display().to_string());
    fixture.log_file = Some(world.fixture_log.display().to_string());
    fixture.record_session_params = true;
    fixture.record_config_options = true;
    fixture.record_prompts = true;
    fixture.expect_plain_mcp_boundary = true;
    fixture.controls.models = ["initial-model", MODEL]
        .into_iter()
        .map(|id| FakeModelSpec {
            id: id.into(),
            name: id.into(),
            description: None,
        })
        .collect();
    fixture.controls.current_model = "initial-model".into();
    fixture.controls.current_effort = "low".into();
    fixture.controls.effort_options = ["low", "medium", "high"]
        .into_iter()
        .map(|value| FakeOptionSpec {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
        })
        .collect();
    fixture.controls.booleans.insert("brave_mode".into(), false);
    fixture.attach = Some(AttachScript {
        expect_session_id: Some(NATIVE.into()),
        forbid_replay_from: true,
        steps: vec![
            text("native replay marker must not enter canonical history"),
            finish(),
        ],
        ..AttachScript::default()
    });
    fixture.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("session fixture answer"), finish()],
    }];
    fixture.repeat_last_prompt = true;
    world.seed_fake_harness("fixture", &fixture);
    Ok(dunce::canonicalize(&project)?)
}

fn require(response: HostResponse, expected: u16) -> Value {
    assert_eq!(response.status, expected, "{response:?}");
    response.body
}

async fn create(client: &HostClient) -> anyhow::Result<String> {
    let body = require(
        client
            .create_session(json!({"harness":"fixture","workspace":"project"}))
            .await?,
        201,
    );
    Ok(body["id"]
        .as_str()
        .context("missing logical session ID")?
        .to_owned())
}

async fn controls(client: &HostClient, id: &str) -> anyhow::Result<Value> {
    Ok(require(
        client.get(&format!("/api/sessions/{id}/controls")).await?,
        200,
    ))
}

fn control<'a>(controls: &'a Value, id: &str) -> anyhow::Result<&'a Value> {
    controls["config_options"]
        .as_array()
        .context("missing session configOptions")?
        .iter()
        .find(|option| option["id"] == id)
        .context("missing control")
}

fn candidate(harness_id: &str, intelligence: u8) -> Value {
    json!({
        "harness_id": harness_id,
        "model_id": null,
        "effort": null,
        "intelligence": intelligence,
        "note": null,
    })
}

async fn save_setup(
    client: &HostClient,
    setup: &Value,
    revision: &Value,
    expected: u16,
) -> anyhow::Result<Value> {
    let body = json!({"setup":setup,"expected_revision":revision});
    Ok(require(
        client.put_json("/api/tier-setup", body).await?,
        expected,
    ))
}

#[tokio::test]
async fn host_tier_changes_check_revision_and_apply_to_new_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world)?;
    let store = LocalEventStore::open(&world.data_dir).await?;
    store.set_model_effort("fixture", MODEL, "high").await?;
    drop(store);
    let (host, client, _) = launch_host(&world, true).await?;
    assert_eq!(
        require(client.get("/api/settings").await?, 200)["tier_mode"],
        "solo"
    );
    let initial = require(client.get("/api/tier-setup").await?, 200);
    assert_eq!(initial["setup"]["lead_harness"], "fixture");
    assert!(initial["setup"]["lead_model"].is_null());

    let mut refused = initial["setup"].clone();
    refused["worker_candidates"] = json!([candidate("absent", 5)]);
    save_setup(&client, &refused, &initial["revision"], 400).await?;
    refused["worker_candidates"] = json!([candidate("fixture", 5), candidate("fixture", 9)]);
    save_setup(&client, &refused, &initial["revision"], 400).await?;
    refused["worker_candidates"] = json!([candidate("fixture", 11)]);
    save_setup(&client, &refused, &initial["revision"], 400).await?;
    assert_eq!(
        require(client.get("/api/tier-setup").await?, 200),
        initial,
        "a refused setup changed something"
    );

    let mut wanted = initial["setup"].clone();
    wanted["lead_model"] = json!(MODEL);
    wanted["lead_effort"] = json!("medium");
    wanted["worker_candidates"] = json!([candidate("fixture", 7)]);
    wanted["concurrency_limits"] =
        json!([{"harness_id":"fixture","model_id":null,"max_concurrent":2}]);
    let saved = save_setup(&client, &wanted, &initial["revision"], 200).await?;
    assert_eq!(saved["setup"], wanted);
    assert_ne!(saved["revision"], initial["revision"]);
    save_setup(&client, &initial["setup"], &initial["revision"], 409).await?;
    assert_eq!(require(client.get("/api/tier-setup").await?, 200), saved);
    let id = create(&client).await?;
    let options = controls(&client, &id).await?;
    assert_eq!(control(&options, "model")?["kind"]["current_value"], MODEL);
    assert_eq!(
        control(&options, "effort")?["kind"]["current_value"],
        "medium"
    );
    assert_eq!(
        control(&options, "brave_mode")?["kind"],
        json!({"type":"boolean","current_value":false})
    );
    let closed = host.wait_exit(15).await?;
    assert!(closed.success(), "host did not stop: {}", closed.stderr);
    let records = parse_jsonl(&fs::read_to_string(world.path("fixture.jsonl"))?);
    let applied: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "set_config")
        .map(|row| (row["config"].as_str(), row["value"].as_str()))
        .collect();
    assert_eq!(
        applied,
        [
            (Some("model"), Some(MODEL)),
            (Some("effort"), Some("medium"))
        ]
    );
    world.assert_clean_fixture();
    Ok(())
}

async fn completed_turn(client: &HostClient, id: &str, prompt: &str) -> anyhow::Result<Vec<Value>> {
    let mut feed = client.stream_sse(id).await?;
    let submitted = require(client.submit_prompt(id, prompt).await?, 202);
    let turn = submitted["turn_id"].as_str().context("missing turn ID")?;
    tokio::time::timeout(LONGEST_WAIT, async {
        loop {
            let event = feed
                .next_event(LONGEST_WAIT.as_secs())
                .await?
                .context("turn stream closed")?;
            let row: Value = serde_json::from_str(&event.data)?;
            if row["kind"] == "prompt_finished" && row["turn_id"] == turn {
                return Ok::<_, anyhow::Error>(());
            }
        }
    })
    .await??;
    Ok(serde_json::from_value(require(
        client.events(id, Some(0)).await?,
        200,
    ))?)
}

async fn assert_listed(
    client: &HostClient,
    id: &str,
    project: &Path,
    title: Option<&str>,
    active: bool,
) -> anyhow::Result<()> {
    let listed = require(client.get("/api/sessions").await?, 200);
    let rows = listed.as_array().context("session list")?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], id);
    assert_eq!(rows[0]["cwd"].as_str().map(Path::new), Some(project));
    assert!(
        rows[0]["created_at_ms"]
            .as_i64()
            .is_some_and(|value| value > 0)
    );
    assert!(rows[0]["last_activity_ms"].as_i64() >= rows[0]["created_at_ms"].as_i64());
    assert_eq!(rows[0]["harness"], "fixture");
    assert_eq!(rows[0]["title"].as_str(), title);
    assert_eq!(rows[0]["active"], active);
    assert_eq!(rows[0]["working"], false);
    Ok(())
}

async fn assert_effort_switches_from_high_to_medium(
    client: &HostClient,
    id: &str,
) -> anyhow::Result<()> {
    assert_eq!(
        control(&controls(client, id).await?, "effort")?["kind"]["current_value"],
        "high"
    );
    assert_eq!(
        require(
            client
                .post_json(
                    &format!("/api/sessions/{id}/effort"),
                    json!({"thought_level":"medium"})
                )
                .await?,
            200
        ),
        json!({"thought_level":"medium"})
    );
    assert_eq!(
        control(&controls(client, id).await?, "effort")?["kind"]["current_value"],
        "medium"
    );
    Ok(())
}

async fn assert_live_lease_blocks_another_process(world: &AcpcWorld, id: &str) {
    let colliding = world
        .run(&["--resume", id, "--prompt", "unexpected collision"], 10)
        .await;
    assert!(
        !colliding.success(),
        "another process acquired the live lease: {colliding:?}"
    );
    assert!(
        colliding
            .stderr
            .contains("the session is open in another acpc"),
        "{colliding:?}"
    );
}

fn assert_resume_extends_replay_once(resumed: &[Value], saved: &[Value]) {
    assert!(resumed.starts_with(saved));
    assert_eq!(
        resumed
            .iter()
            .filter(|row| row["kind"] == "harness_bound")
            .count(),
        1
    );
    assert_eq!(
        resumed
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        2
    );
    assert!(
        !resumed
            .iter()
            .any(|row| row.to_string().contains("native replay marker"))
    );
}

fn assert_native_session_attached_once(records: &[Value], project: &Path) {
    let opened: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "session_new")
        .collect();
    let attached: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "session_attach")
        .collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0]["method"], "session/load");
    assert_eq!(attached[0]["session_id"], NATIVE);
    assert_eq!(attached[0]["cwd"].as_str().map(Path::new), Some(project));
}

fn assert_stored_effort_precedes_fresh_prompt(fresh: &[Value]) -> anyhow::Result<()> {
    assert_eq!(
        fresh.first().context("missing fresh native session")?["kind"],
        "session_new"
    );
    let updated = fresh
        .iter()
        .position(|row| {
            row["kind"] == "set_config" && row["config"] == "effort" && row["value"] == "medium"
        })
        .context("fresh process did not apply stored effort")?;
    let submitted = fresh
        .iter()
        .position(|row| row["kind"] == "prompt" && row["text"] == "fresh command")
        .context("fresh prompt was not submitted")?;
    assert!(updated < submitted);
    Ok(())
}

#[tokio::test]
async fn host_names_the_folder_of_a_session_of_another_folder() -> anyhow::Result<()> {
    let mut world = AcpcWorld::new();
    let project = seed(&world)?;
    let (first, client, _) = launch_host(&world, true).await?;
    let id = create(&client).await?;
    world.workspace = world.path("other");
    fs::create_dir(&world.workspace)?;
    let (second, elsewhere, _) = launch_host(&world, true).await?;
    let resume = format!("/api/sessions/{id}/resume");
    let folder = project.to_str().context("folder is not UTF-8")?;
    let open = elsewhere.post_json(&resume, json!({})).await?;
    assert_eq!(open.status, 421, "{open:?}");
    assert!(open.raw.contains(folder), "{open:?}");
    assert!(first.wait_exit(15).await?.success());
    let released = elsewhere.post_json(&resume, json!({})).await?;
    assert_eq!(released.status, 421, "{released:?}");
    assert!(released.raw.contains(folder), "{released:?}");
    assert!(second.wait_exit(15).await?.success());
    Ok(())
}

#[tokio::test]
async fn a_folder_keeps_every_session_that_was_started_or_continued() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world)?;
    let (host, client, _) = launch_host(&world, true).await?;
    let first = create(&client).await?;
    let release = format!("/api/sessions/{first}/release");
    require(client.post_json(&release, json!({})).await?, 204);
    let started = futures_util::future::try_join_all((0..18).map(|_| create(&client))).await?;
    let resume = format!("/api/sessions/{first}/resume");
    require(client.post_json(&resume, json!({})).await?, 201);
    for id in started.iter().chain([&first]) {
        controls(&client, id).await?;
    }
    assert!(host.wait_exit(15).await?.success());
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn host_releases_session_lease_without_rewriting_replay_and_remembers_effort()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let project = seed(&world)?;
    let store = LocalEventStore::open(&world.data_dir).await?;
    store
        .set_harness_default_model("fixture", Some(MODEL))
        .await?;
    store.set_model_effort("fixture", MODEL, "high").await?;
    drop(store);
    let (host, client, _) = launch_host(&world, true).await?;
    let id = create(&client).await?;
    let base = format!("/api/sessions/{id}");
    let resume = format!("{base}/resume");
    let release = format!("{base}/release");
    assert_listed(&client, &id, &project, None, true).await?;
    assert_effort_switches_from_high_to_medium(&client, &id).await?;
    let saved = completed_turn(&client, &id, "before release").await?;
    require(client.post_json(&resume, json!({})).await?, 409);
    assert_live_lease_blocks_another_process(&world, &id).await;
    let records = || -> anyhow::Result<Vec<Value>> {
        Ok(parse_jsonl(&fs::read_to_string(
            world.path("fixture.jsonl"),
        )?))
    };
    assert!(!records()?.iter().any(|row| row["kind"] == "session_attach"));
    require(client.post_json(&release, json!({})).await?, 204);
    assert_listed(&client, &id, &project, Some("before release"), false).await?;
    assert_eq!(
        require(client.events(&id, Some(0)).await?, 200),
        json!(saved)
    );
    assert_eq!(
        require(client.post_json(&resume, json!({})).await?, 201),
        json!({"id":id})
    );
    require(client.post_json(&resume, json!({})).await?, 409);
    assert_eq!(
        require(client.events(&id, Some(0)).await?, 200),
        json!(saved)
    );
    let resumed = completed_turn(&client, &id, "after resume").await?;
    assert_resume_extends_replay_once(&resumed, &saved);
    let before_restart = records()?;
    assert_native_session_attached_once(&before_restart, &project);
    require(client.post_json(&release, json!({})).await?, 204);
    let closed = host.wait_exit(15).await?;
    assert!(closed.success(), "host did not stop: {}", closed.stderr);
    let store = LocalEventStore::open(&world.data_dir).await?;
    assert_eq!(
        store.get_model_effort("fixture", MODEL).await?.as_deref(),
        Some("medium")
    );
    drop(store);
    let restarted = world
        .run_in(
            &["--harness", "fixture", "--prompt", "fresh command"],
            &project,
            15,
        )
        .await;
    assert!(restarted.success(), "fresh acpc process: {restarted:?}");
    let all = records()?;
    assert!(all.starts_with(&before_restart));
    let fresh = &all[before_restart.len()..];
    assert_stored_effort_precedes_fresh_prompt(fresh)?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_save_keeps_what_the_client_leaves_out_and_checks_what_it_sends() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world)?;
    let (host, client, _) = launch_host(&world, true).await?;
    let initial = require(client.get("/api/tier-setup").await?, 200);
    let mut wanted = initial["setup"].clone();
    wanted["lead_model"] = json!(MODEL);
    wanted["lead_effort"] = json!("medium");
    wanted["worker_candidates"] = json!([candidate("fixture", 7)]);
    wanted["concurrency_limits"] =
        json!([{"harness_id":"fixture","model_id":null,"max_concurrent":2}]);
    let saved = save_setup(&client, &wanted, &initial["revision"], 200).await?;

    let only_policy = json!({"delegation_policy":"coordinator"});
    let changed = save_setup(&client, &only_policy, &saved["revision"], 200).await?;
    wanted["delegation_policy"] = json!("coordinator");
    assert_eq!(changed["setup"], wanted);

    let too_long = json!({"delegation_timeout_secs":86_401});
    save_setup(&client, &too_long, &changed["revision"], 400).await?;
    require(client.put_json("/api/settings", too_long).await?, 400);
    for seconds in [86_400, 0] {
        let timeout = json!({"delegation_timeout_secs":seconds});
        require(client.put_json("/api/settings", timeout).await?, 204);
        let setup = require(client.get("/api/tier-setup").await?, 200);
        assert_eq!(setup["setup"]["delegation_timeout_secs"], seconds);
    }
    require(
        client
            .put_json("/api/settings", json!({"theme":"dark"}))
            .await?,
        204,
    );
    assert_eq!(require(client.get("/api/tier-setup").await?, 200), changed);
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}

#[tokio::test]
async fn a_profile_may_have_any_name_without_a_slash() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("fixture", &Scenario::v1());
    let (host, client, _) = launch_host(&world, true).await?;
    let profile = json!({"name":"","tier_mode":"solo","lead_harness":"fixture","lead_model":null});
    let refused = "a".repeat(201);
    for (path, status) in [
        ("Pr%C3%BCfung%20gro%C3%9F", 204),
        ("%E5%BF%AB%E9%80%9F", 204),
        ("50%25%20cheaper%3F", 204),
        ("fast%2Fcheap", 400),
        ("two%0Alines", 400),
        (refused.as_str(), 400),
    ] {
        let saved = client
            .put_json(&format!("/api/profiles/{path}"), profile.clone())
            .await?;
        assert_eq!(saved.status, status, "{path}: {saved:?}");
    }
    let profiles = require(client.get("/api/profiles").await?, 200);
    let names: Vec<_> = profiles
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|profile| profile["name"].as_str())
        .collect();
    assert_eq!(names, ["50% cheaper?", "Prüfung groß", "快速"]);
    require(
        client
            .delete("/api/profiles/Pr%C3%BCfung%20gro%C3%9F")
            .await?,
        204,
    );
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}
