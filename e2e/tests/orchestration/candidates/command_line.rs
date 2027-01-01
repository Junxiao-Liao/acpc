use std::path::Path;

use acpc_e2e::acpc_world::{AcpcWorld, Completed};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{FakeVersion, Step, finish, text};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, wait_until_workers_reported,
};
use futures_util::future::join_all;
use serde_json::json;

use super::support::{
    FINAL, ROOT, candidate, delegate, join_and_finish, limit, script, seed_answering_workers,
    started, started_assignments,
};

const MODEL_WITH_OPTIONS: &str = "large[effort=high,context=200k]";

async fn fusion(world: &AcpcWorld, arguments: &[&str]) -> Completed {
    world.run(&[&["fusion"], arguments].concat(), 15).await
}

async fn assert_refused(world: &AcpcWorld, arguments: &[&str], reason: &str) {
    let refused = fusion(world, &[&["set"], arguments].concat()).await;
    assert!(!refused.success(), "{arguments:?} was accepted");
    assert!(
        refused.stderr.contains(reason),
        "{arguments:?} should say {reason:?}:\n{}",
        refused.stderr
    );
}

#[tokio::test]
async fn candidates_and_limits_are_set_and_shown() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_answering_workers(&world, &world.path("unused-gate"));
    let large = format!("harness=worker,model={MODEL_WITH_OPTIONS},effort=high,intelligence=9");
    let limited_large = format!("harness=worker,model={MODEL_WITH_OPTIONS},max=1");
    let saved = fusion(
        &world,
        &[
            "set",
            "--mode",
            "2-tier",
            "--lead",
            "other",
            "--worker-candidate",
            &large,
            "--worker-candidate",
            "harness=other",
            "--limit",
            "harness=worker,max=4",
            "--limit",
            &limited_large,
            "--delegation-policy",
            "required",
            "--allow-automated-workers",
            "false",
        ],
    )
    .await;
    assert!(saved.success(), "{}", saved.stderr);
    let works_alone = "works alone until --allow-automated-workers true";
    assert!(saved.stdout.contains(works_alone), "{}", saved.stdout);

    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    let expected = candidate("worker", Some(MODEL_WITH_OPTIONS), 9);
    assert_eq!(
        settings.worker_candidates,
        [
            expected.with_effort(Some("high".to_owned())),
            candidate("other", None, 5)
        ]
    );
    assert_eq!(
        settings.concurrency_limits,
        [
            limit("worker", None, 4),
            limit("worker", Some(MODEL_WITH_OPTIONS), 1)
        ]
    );
    let shown = fusion(&world, &["show"]).await;
    let expected = "\
mode:              2-tier
lead:              other
worker:            worker · large[effort=high,context=200k] · high · intelligence 9/10
worker:            other · intelligence 5/10
limit:             worker · 4 at once
limit:             worker/large[effort=high,context=200k] · 1 at once
delegation:        required
task timeout:      no limit
workers allowed:   no
session brief:     yes
";
    assert_eq!(shown.stdout, expected);
    assert!(
        saved.stdout.starts_with(expected),
        "set does not show what it saved:\n{}",
        saved.stdout
    );

    let changed = fusion(
        &world,
        &[
            "set",
            "--limit",
            "harness=worker,max=none",
            "--limit",
            "harness=other,max=2",
            "--mode",
            "2-tier",
        ],
    )
    .await;
    assert!(changed.success(), "{}", changed.stderr);
    assert!(!changed.stdout.contains(works_alone), "{}", changed.stdout);
    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    assert_eq!(settings.worker_candidates.len(), 2, "{settings:?}");
    assert_eq!(
        settings.concurrency_limits,
        [
            limit("other", None, 2),
            limit("worker", Some(MODEL_WITH_OPTIONS), 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn unclear_candidates_and_limits_are_refused() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_answering_workers(&world, &world.path("unused-gate"));
    let candidate_errors = [
        ("model=large", "harness=... is missing"),
        ("harness=worker,level=3", "unknown field 'level'"),
        ("harness=worker,harness=other", "'harness' is given twice"),
        (
            "harness=worker,intelligence=smart",
            "intelligence must be a number",
        ),
        ("harness=worker,intelligence=11", "between 1 and 10"),
        ("harness=absent", "absent"),
        ("worker", "'worker' is not a field"),
    ];
    for (value, reason) in candidate_errors {
        assert_refused(&world, &["--worker-candidate", value], reason).await;
    }
    assert_refused(
        &world,
        &[
            "--worker-candidate",
            "harness=worker",
            "--worker-candidate",
            "harness=worker,intelligence=9",
        ],
        "twice",
    )
    .await;
    for (value, reason) in [
        ("harness=worker", "max=... is missing"),
        ("harness=worker,max=few", "max must be a number"),
        ("harness=worker,max=0", "at least 1"),
        ("harness=absent,max=2", "absent"),
    ] {
        assert_refused(&world, &["--limit", value], reason).await;
    }
    assert_refused(
        &world,
        &["--worker", "worker", "--worker-candidate", "harness=other"],
        "cannot be used with",
    )
    .await;
    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    assert!(settings.worker_candidates.is_empty(), "{settings:?}");
    assert!(settings.concurrency_limits.is_empty(), "{settings:?}");
    Ok(())
}

fn lead_steps(gate: &Path) -> Vec<Step> {
    let mut steps = vec![
        delegate(
            json!({"tasks":[{"task":"beta task","label":"beta","candidate":"other"}]}),
            "delegated",
        ),
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "release".into(),
        },
    ];
    steps.extend(wait_until_workers_reported(gate, &["beta task"]));
    steps.extend([text("waiting"), finish()]);
    steps
}

#[tokio::test]
async fn candidates_can_be_given_for_one_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    seed_answering_workers(&world, &gate);
    let (mut lead, log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, true, false);
    lead.prompts = vec![script(lead_steps(&gate)), join_and_finish()];
    world.seed_fake_harness_as("lead", &lead, true);

    let finished = world
        .prompt_extra(
            "lead",
            ROOT,
            &[
                "--worker-candidate",
                "harness=worker,model=large,intelligence=9",
                "--worker-candidate",
                "harness=other,intelligence=4",
            ],
        )
        .await;
    assert!(finished.success(), "{}", finished.stderr);
    assert_eq!(finished.stdout, format!("waiting\n{FINAL}"));
    assert_logs_clean(&[log]);
    assert_eq!(
        started_assignments(&world).await?,
        [started("beta", "other", None, 1)]
    );
    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    assert!(settings.worker_candidates.is_empty(), "{settings:?}");
    Ok(())
}

#[tokio::test]
async fn commands_that_run_at_the_same_time_do_not_undo_each_other() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_answering_workers(&world, &world.path("unused-gate"));
    for round in 1..=8 {
        let worker = format!("harness=worker,intelligence={round}");
        let max = format!("harness=worker,max={round}");
        let commands = [
            ["set", "--worker-candidate", &worker],
            ["set", "--limit", &max],
            ["set", "--mode", "2-tier"],
        ];
        for command in join_all(commands.iter().map(|command| fusion(&world, command))).await {
            assert!(command.success(), "{}", command.stderr);
        }
        let settings = db::open_store(&world.data_dir)
            .await?
            .load_settings()
            .await?;
        let intelligence = u8::try_from(round)?;
        assert_eq!(
            settings.worker_candidates,
            [candidate("worker", None, intelligence)]
        );
        assert_eq!(settings.concurrency_limits, [limit("worker", None, round)]);
    }
    Ok(())
}

#[tokio::test]
async fn a_worker_without_an_effort_keeps_following_the_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_answering_workers(&world, &world.path("unused-gate"));
    db::open_store(&world.data_dir)
        .await?
        .set_model_effort("worker", "", "high")
        .await?;
    let chosen = fusion(&world, &["set", "--worker", "worker"]).await;
    assert!(chosen.success(), "{}", chosen.stderr);
    let settings = db::open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?;
    assert_eq!(settings.worker_candidates, [candidate("worker", None, 5)]);
    Ok(())
}

#[tokio::test]
async fn a_note_about_a_candidate_is_set_shown_and_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_answering_workers(&world, &world.path("unused-gate"));
    let with_note = "harness=worker,intelligence=3,note=use for exploration, never for edits";
    let saved = fusion(
        &world,
        &[
            "set",
            "--mode",
            "2-tier",
            "--lead",
            "other",
            "--worker-candidate",
            with_note,
        ],
    )
    .await;
    assert!(saved.success(), "{}", saved.stderr);
    let shown = "worker:            worker · use for exploration, never for edits\n";
    assert!(saved.stdout.contains(shown), "{}", saved.stdout);

    let changed = fusion(&world, &["set", "--worker-model", "large"]).await;
    let shown = "worker:            worker · large · use for exploration, never for edits\n";
    assert!(changed.stdout.contains(shown), "{}", changed.stdout);

    let too_long = format!("harness=worker,note={}", "long ".repeat(80));
    assert_refused(
        &world,
        &["--worker-candidate", &too_long],
        "is longer than 300 characters",
    )
    .await;
    Ok(())
}
