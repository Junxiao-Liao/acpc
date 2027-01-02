use acpc_core::{TierCandidate, TierMode};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::tui_support::click_text;

use super::support::*;

async fn seed_roster(
    world: &AcpcWorld,
    mode: TierMode,
    middle: Vec<TierCandidate>,
    worker: Vec<TierCandidate>,
) -> anyhow::Result<()> {
    let scenario = pty_mock_scenario(&world.fixture_log);
    world.seed_fake_harness("lead", &scenario);
    world.seed_fake_harness_as("mid", &scenario, false);
    world.seed_fake_harness_as("lh", &scenario, false);
    let store = db::open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = mode;
    setup.lead_harness = Some("lead".into());
    setup.middle_candidates = middle;
    setup.worker_candidates = worker;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    Ok(())
}

fn candidate(harness: &str, model: &str) -> TierCandidate {
    TierCandidate::new(harness).with_model(Some(model.into()))
}

#[tokio::test]
async fn welcome_card_shows_workspace_roster_and_header_replaces_plus_counts() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let git_dir = world.workspace.join(".git");
    std::fs::create_dir_all(&git_dir)?;
    std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/feature-polish\n")?;
    seed_roster(
        &world,
        TierMode::ThreeTier,
        vec![candidate("mid", "mid-alpha")],
        vec![
            candidate("lh", "worker-a"),
            candidate("lh", "worker-b"),
            candidate("lh", "worker-c"),
        ],
    )
    .await?;

    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        120,
        36,
    )?;
    wait_screen(&pty, "feature-polish", 10).await?;
    let wide = pty.screen_text();
    let header = wide.lines().next().unwrap_or_default();
    assert!(
        header.contains("1 mid · 3 workers") && !header.contains("+2"),
        "expected labeled 3-tier header without +2:\n{wide}"
    );
    for expected in [
        "acpc v",
        "╭",
        "╰",
        "Lead",
        "Middle",
        "Workers",
        "/connect",
        "/tiers",
        "/resume",
        "/help",
        "Harnesses",
        "Commands & keys",
    ] {
        assert!(wide.contains(expected), "missing {expected:?}:\n{wide}");
    }
    assert!(
        !wide.contains("acpc v0.0.0"),
        "welcome card printed e2e placeholder version:\n{wide}"
    );
    let connect_row = screen_row(&wide, "/connect").expect("/connect row");
    let resume_row = screen_row(&wide, "/resume").expect("/resume row");
    assert_eq!(
        connect_row, resume_row,
        "wide welcome card should lay actions in 2 columns:\n{wide}"
    );

    pty.resize(60, 20)?;
    let commands = ["/connect", "/tiers", "/resume", "/help"];
    wait_until_screen(
        &pty,
        "a narrow card with its actions in 1 column",
        |narrow| {
            commands.iter().all(|command| narrow.contains(command))
                && screen_row(narrow, "/connect") != screen_row(narrow, "/resume")
        },
    )
    .await?;

    pty.resize(120, 36)?;
    wait_until_screen(&pty, "a wide card with its actions in 2 columns", |wide| {
        wide.contains("/connect") && screen_row(wide, "/connect") == screen_row(wide, "/resume")
    })
    .await?;
    click_text(&pty, "/tiers")?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TIERS_SCREEN], 5).await?;
    exit_success(pty, "welcome and header TUI").await?;
    Ok(())
}

#[tokio::test]
async fn two_tier_header_shows_single_worker_name_or_count() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_roster(
        &world,
        TierMode::TwoTier,
        Vec::new(),
        vec![candidate("lh", "worker-a")],
    )
    .await?;
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        120,
        36,
    )?;
    wait_screen(&pty, "→ lh/worker-a", 10).await?;
    exit_success(pty, "single worker header TUI").await?;

    let many_world = AcpcWorld::new();
    seed_roster(
        &many_world,
        TierMode::TwoTier,
        Vec::new(),
        vec![
            candidate("lh", "worker-a"),
            candidate("lh", "worker-b"),
            candidate("lh", "worker-c"),
        ],
    )
    .await?;
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--data-dir".into(),
            many_world.data_dir.display().to_string(),
        ],
        &[],
        &many_world.workspace,
        120,
        36,
    )?;
    wait_screen(&pty, "→ 3 workers", 10).await?;
    assert_screen_absent(&pty, "+2");
    exit_success(pty, "multi worker header TUI").await?;
    Ok(())
}
