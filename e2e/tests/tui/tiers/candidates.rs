use acpc_core::{ConcurrencyLimit, TierCandidate, TierMode, TierSetup};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::{focused_row_text, press_and_wait_for_marked_row};

use crate::commands::support::*;

const LONG_MODEL: &str =
    "provider/very-long-organisation-name/omega-reasoning-preview-2026-12-01-extended-context";

fn with_intelligence(harness: &str, model: Option<&str>, intelligence: u8) -> TierCandidate {
    TierCandidate {
        intelligence,
        ..TierCandidate::new(harness).with_model(model.map(str::to_owned))
    }
}

fn limit(harness: &str, model: Option<&str>, max_concurrent: u32) -> ConcurrencyLimit {
    ConcurrencyLimit {
        harness_id: harness.to_owned(),
        model_id: model.map(str::to_owned),
        max_concurrent,
    }
}

async fn save_workers(
    world: &AcpcWorld,
    workers: Vec<TierCandidate>,
    limits: Vec<ConcurrencyLimit>,
) -> anyhow::Result<()> {
    let store = open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = TierMode::TwoTier;
    setup.allow_automated_workers = true;
    setup.worker_candidates = workers;
    setup.concurrency_limits = limits;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    Ok(())
}

async fn saved_setup(
    world: &AcpcWorld,
    expected: impl Fn(&TierSetup) -> bool,
) -> anyhow::Result<TierSetup> {
    for _ in 0..40 {
        let setup = open_store(&world.data_dir).await?.load_tier_setup().await?;
        if expected(&setup) {
            return Ok(setup);
        }
        settle(75).await;
    }
    let setup = open_store(&world.data_dir).await?.load_tier_setup().await?;
    anyhow::bail!("the expected tier setup was not saved: {setup:?}")
}

async fn open_tiers(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/tiers").await?;
    wait_screen(pty, "Tiers", 5).await?;
    wait_screen(pty, "Esc close", 5).await?;
    wait_screen_clear(pty, &["Loading"], 6).await?;
    settle(200).await;
    Ok(())
}

async fn press(pty: &PtySessionHandle, key: &[u8], times: usize) -> anyhow::Result<()> {
    for _ in 0..times {
        press_and_wait_for_marked_row(pty, key).await?;
    }
    Ok(())
}

#[tokio::test]
async fn candidates_with_intelligence_and_limits_are_edited_with_the_keyboard() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    save_workers(
        &world,
        vec![with_intelligence("worker", None, 5)],
        Vec::new(),
    )
    .await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    open_tiers(&pty).await?;
    assert_screen_absent(&pty, "Intelligence");
    focus_row_down(&pty, "Add candidate", 12).await?;
    press(&pty, ENTER, 1).await?;
    wait_screen(&pty, "Remove candidate", 3).await?;
    press(&pty, UP, 1).await?;
    press(&pty, RIGHT, 3).await?;
    wait_screen(&pty, "8/10", 5).await?;
    let row = focused_row_text(&pty.screen_text(), "Intelligence").unwrap_or_default();
    assert!(
        row.contains("8/10"),
        "the intelligence was not raised: {row}"
    );
    focus_row_down(&pty, "default model", 12).await?;
    press(&pty, ENTER, 1).await?;
    focus_row_down(&pty, "Limit", 4).await?;
    press(&pty, RIGHT, 2).await?;
    wait_screen(&pty, "2 at once", 3).await?;
    press(&pty, RIGHT, 13).await?;
    wait_screen(&pty, "64 at once", 3).await?;
    press(&pty, ESC, 1).await?;
    wait_screen(&pty, "Tiers updated", 5).await?;

    let setup = saved_setup(&world, |setup| setup.worker_candidates.len() == 2).await?;
    assert_eq!(
        setup.worker_candidates[0],
        with_intelligence("worker", None, 5)
    );
    assert_eq!(setup.worker_candidates[1].intelligence, 8);
    assert_ne!(setup.worker_candidates[1].harness_id, "worker");
    let [harness_limit] = setup.concurrency_limits.as_slice() else {
        anyhow::bail!("one limit was set: {:?}", setup.concurrency_limits);
    };
    assert_eq!(
        (
            harness_limit.model_id.as_deref(),
            harness_limit.max_concurrent
        ),
        (None, 64)
    );
    wait_screen(&pty, "main → 2 workers", 5).await?;

    open_tiers(&pty).await?;
    focus_row_down(&pty, "Intelligence 8", 12).await?;
    press(&pty, ENTER, 1).await?;
    focus_row_down(&pty, "Remove candidate", 8).await?;
    press(&pty, ENTER, 1).await?;
    wait_screen(&pty, "Remove ", 3).await?;
    wait_screen(&pty, "y remove · n/Esc cancel", 3).await?;
    pty.write(ENTER)?;
    settle(150).await;
    assert_screen(&pty, "y remove · n/Esc cancel");
    pty.write_str("y")?;
    wait_screen_clear(&pty, &["Intelligence 8"], 3).await?;
    press(&pty, ESC, 1).await?;
    let setup = saved_setup(&world, |setup| setup.worker_candidates.len() == 1).await?;
    assert_eq!(
        setup.worker_candidates,
        [with_intelligence("worker", None, 5)]
    );
    exit_success(pty, "tier candidates TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_candidate_that_repeats_another_is_marked_and_not_saved() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let saved = vec![
        with_intelligence("worker", None, 5),
        with_intelligence("lead", None, 9),
    ];
    save_workers(&world, saved, Vec::new()).await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    open_tiers(&pty).await?;
    focus_row_down(&pty, "Intelligence 9", 12).await?;
    press(&pty, ENTER, 1).await?;
    focus_row_down(&pty, "Harness", 2).await?;
    for _ in 0..3 {
        if pty.screen_text().contains("Same as another") {
            break;
        }
        press(&pty, RIGHT, 1).await?;
        settle(150).await;
    }
    assert_screen(&pty, "Same as another");
    press(&pty, ESC, 1).await?;
    let setup = saved_setup(&world, |setup| setup.worker_candidates.len() == 1).await?;
    assert_eq!(
        setup.worker_candidates,
        [with_intelligence("worker", None, 5)]
    );
    exit_success(pty, "repeated candidate TUI").await?;
    Ok(())
}

fn text_without_gaps(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .chars()
        .filter(|shown| !shown.is_whitespace() && !matches!(shown, '│' | '┃'))
        .collect()
}

#[tokio::test]
async fn long_names_and_all_limits_stay_readable_on_a_small_screen() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    save_workers(
        &world,
        vec![
            with_intelligence("worker", Some(LONG_MODEL), 5),
            with_intelligence("lead", None, 9),
        ],
        vec![
            limit("worker", Some(LONG_MODEL), 3),
            limit("worker", Some("retired-model"), 4),
        ],
    )
    .await?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    open_tiers(&pty).await?;
    focus_row_down(&pty, "Intelligence 5", 12).await?;
    let shown = text_without_gaps(&pty);
    assert!(shown.contains(LONG_MODEL), "{}", pty.screen_text());
    assert!(shown.contains("3atonce"), "{}", pty.screen_text());
    press(&pty, ENTER, 1).await?;
    wait_screen(&pty, "Model limit", 3).await?;
    let shown = text_without_gaps(&pty);
    assert_eq!(
        shown.matches(LONG_MODEL).count(),
        1,
        "an opened candidate names its model twice:\n{}",
        pty.screen_text()
    );
    press(&pty, ENTER, 1).await?;

    focus_row_down(&pty, "Intelligence 9", 4).await?;
    for _ in 0..5 {
        press(&pty, DOWN, 1).await?;
        let screen = pty.screen_text();
        if screen
            .lines()
            .any(|line| line.contains('▸') && line.contains("worker"))
        {
            break;
        }
    }
    press(&pty, ENTER, 1).await?;
    wait_screen(&pty, "retired-model · 4 at once", 3).await?;
    exit_tui(&pty).await?;
    Ok(())
}

#[tokio::test]
async fn limits_are_offered_only_when_agents_can_delegate() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    open_tiers(&pty).await?;
    focus_row_down(&pty, "default model", 12).await?;
    press(&pty, ENTER, 1).await?;
    wait_screen(&pty, "Enter fold", 3).await?;
    assert_screen_absent(&pty, "limit");
    assert_screen_absent(&pty, "Limit");
    press(&pty, HOME, 1).await?;
    press(&pty, RIGHT, 1).await?;
    wait_screen(&pty, "Limit", 3).await?;
    assert_screen(&pty, "no limit");
    exit_tui(&pty).await?;
    Ok(())
}

#[tokio::test]
async fn a_setting_that_tiers_does_not_show_is_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.delegation_include_session_brief = false;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    drop(store);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    open_tiers(&pty).await?;
    press(&pty, RIGHT, 1).await?;
    wait_screen(&pty, "2-tier", 3).await?;
    press(&pty, ESC, 1).await?;
    let setup = saved_setup(&world, |setup| setup.tier_mode == TierMode::TwoTier).await?;
    assert!(!setup.delegation_include_session_brief);
    exit_success(pty, "tier settings TUI").await?;
    Ok(())
}

#[tokio::test]
async fn changes_made_elsewhere_while_tiers_is_open_are_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    save_workers(
        &world,
        vec![with_intelligence("worker", None, 5)],
        Vec::new(),
    )
    .await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    open_tiers(&pty).await?;
    let elsewhere = vec![
        with_intelligence("worker", None, 8),
        with_intelligence("lead", None, 3),
    ];
    save_workers(&world, elsewhere.clone(), vec![limit("worker", None, 2)]).await?;
    press(&pty, RIGHT, 1).await?;
    wait_screen(&pty, "3-tier", 3).await?;
    pty.write(ESC)?;
    let setup = saved_setup(&world, |setup| setup.tier_mode == TierMode::ThreeTier).await?;
    assert_eq!(setup.worker_candidates, elsewhere);
    assert_eq!(setup.concurrency_limits, vec![limit("worker", None, 2)]);
    exit_success(pty, "tiers changed elsewhere").await?;
    Ok(())
}

#[tokio::test]
async fn collapsed_candidate_delete_and_model_reset_work_safely() -> anyhow::Result<()> {
    const DELETE_KEY: &[u8] = b"\x1b[3~";
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    store
        .set_harness_default_model("worker", Some("default-model-x"))
        .await?;
    drop(store);
    save_workers(
        &world,
        vec![
            with_intelligence("worker", Some("explicit-worker-model"), 5),
            with_intelligence("lead", None, 9),
        ],
        Vec::new(),
    )
    .await?;

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    open_tiers(&pty).await?;

    focus_row_down(&pty, "Intelligence 9", 12).await?;
    assert_screen(&pty, "Del remove");
    pty.write_str("d")?;
    wait_screen(&pty, "Remove lead?", 3).await?;
    assert_screen(&pty, "y remove · n/Esc cancel");
    pty.write(ENTER)?;
    settle(150).await;
    assert_screen(&pty, "Remove lead?");
    pty.write_str("n")?;
    wait_screen_clear(&pty, &["Remove lead?"], 3).await?;
    assert_screen(&pty, "Intelligence 9");

    pty.write(DELETE_KEY)?;
    wait_screen(&pty, "Remove lead?", 3).await?;
    pty.write_str("y")?;
    wait_screen_clear(&pty, &["Intelligence 9"], 3).await?;
    assert_screen_absent(&pty, "Del remove");

    focus_row_down(&pty, "explicit-worker-model", 8).await?;
    assert_screen(&pty, "Del reset");
    pty.write(DELETE_KEY)?;
    wait_screen_clear(&pty, &["explicit-worker-model"], 3).await?;
    assert_screen(&pty, "harness default: default-model-x");

    focus_row_down(&pty, "default-model-x · no limit", 10).await?;
    press(&pty, ENTER, 1).await?;
    focus_row_down(&pty, "Model", 4).await?;
    assert_screen(&pty, "Del reset");
    pty.write(DELETE_KEY)?;
    wait_screen_clear(&pty, &["default-model-x"], 3).await?;

    press(&pty, ESC, 1).await?;
    let setup = saved_setup(&world, |setup| {
        setup.worker_candidates.len() == 1 && setup.worker_candidates[0].model_id.is_none()
    })
    .await?;
    assert_eq!(setup.worker_candidates[0].harness_id, "worker");
    let worker = open_store(&world.data_dir)
        .await?
        .list_harnesses()
        .await?
        .remove("worker")
        .ok_or_else(|| anyhow::anyhow!("worker harness missing"))?;
    assert_eq!(worker.default_model, None);
    exit_success(pty, "collapsed candidate delete and model reset").await?;
    Ok(())
}
