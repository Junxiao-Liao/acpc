use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    CostSpec, FakeModelSpec, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::tui_support::{ENTER, ESC, exit_tui, mouse_click, settle, wait_screen_clear};

const COLS: u16 = 84;
const ROWS: u16 = 30;
const LONG_MODEL: &str = "openrouter/nvidia/nemotron-3.5-super-vl:free";
const SHORT_MODEL: &str = "nemotron-3.5-super-vl:free";

fn scenario() -> Scenario {
    let mut scenario = Scenario::v2()
        .named("bottom-bar-mock")
        .session("bottom-session");
    scenario.controls.models = vec![
        FakeModelSpec {
            id: LONG_MODEL.into(),
            name: "Nemotron".into(),
            description: None,
        },
        FakeModelSpec {
            id: "model-alpha".into(),
            name: "Alpha".into(),
            description: None,
        },
        FakeModelSpec {
            id: "model-beta".into(),
            name: "Beta".into(),
            description: None,
        },
        FakeModelSpec {
            id: "model-gamma".into(),
            name: "Gamma".into(),
            description: None,
        },
    ];
    scenario.controls.current_model = LONG_MODEL.into();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("bottombar answer"), finish()],
    }];
    scenario
}

fn spawn_tui(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    spawn_sized_tui(world, COLS, ROWS)
}

fn spawn_sized_tui(world: &AcpcWorld, cols: u16, rows: u16) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
        cols,
        rows,
    )
}

fn header(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn bottom_line(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .lines()
        .last()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn the_header_alone_names_the_harness_and_model_of_every_tier() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = scenario();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    world.seed_fake_harness("lead", &scenario);
    world.seed_fake_harness_as("worker", &scenario, false);
    let configured = world
        .run_in(
            &[
                "fusion",
                "set",
                "--mode",
                "2",
                "--lead",
                "lead",
                "--lead-model",
                LONG_MODEL,
                "--worker",
                "worker",
                "--worker-model",
                "model-beta",
                "--allow-automated-workers",
                "true",
            ],
            &world.workspace,
            10,
        )
        .await;
    assert!(
        configured.success(),
        "fusion fixture configuration failed: {configured:?}"
    );
    let pty = spawn_tui(&world)?;
    pty.wait_for_text("Type a message to start the session", 10)
        .await?;
    settle(400).await;
    let header = header(&pty);
    let expected = format!("lead/{SHORT_MODEL} → worker/model-beta");
    assert!(
        header.contains(&expected),
        "expected {expected:?} in the header: {header:?}\n{}",
        pty.screen_text()
    );
    let bottom = bottom_line(&pty);
    for forbidden in ["lead", "worker", "[offline]", "[2-tier]", "Tiers", "·"] {
        assert!(
            !bottom.contains(forbidden),
            "the bottom bar repeats {forbidden:?}: {bottom:?}"
        );
    }
    let screen = pty.screen_text();
    for once in [SHORT_MODEL, "model-beta"] {
        assert_eq!(screen.matches(once).count(), 1, "{once:?}:\n{screen}");
    }

    let column = header
        .chars()
        .collect::<String>()
        .split("worker/")
        .next()
        .map(|before| before.chars().count() as u16 + 1)
        .expect("worker tier in the header");
    pty.write(&mouse_click(column, 1))?;
    pty.wait_for_text("1-tier", 5).await?;
    assert!(
        !pty.screen_text().contains("[Save]"),
        "obsolete tiers save chrome rendered through topology click:\n{}",
        pty.screen_text()
    );
    pty.write(ESC)?;
    settle(300).await;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "bottom bar TUI exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn the_header_keeps_the_order_lead_middle_worker() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = scenario();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    world.seed_fake_harness("lead", &scenario);
    world.seed_fake_harness_as("middle", &scenario, false);
    world.seed_fake_harness_as("worker", &scenario, false);
    let configured = world
        .run_in(
            &[
                "fusion",
                "set",
                "--mode",
                "3",
                "--lead",
                "lead",
                "--lead-model",
                "model-alpha",
                "--middle",
                "middle",
                "--middle-model",
                "model-beta",
                "--worker",
                "worker",
                "--worker-model",
                "model-gamma",
                "--allow-automated-workers",
                "true",
            ],
            &world.workspace,
            10,
        )
        .await;
    assert!(
        configured.success(),
        "three-tier fixture configuration failed: {configured:?}"
    );
    let pty = spawn_tui(&world)?;
    pty.wait_for_text("Type a message to start the session", 10)
        .await?;
    settle(400).await;
    let header = header(&pty);
    let expected = "lead/model-alpha → middle/model-beta → worker/model-gamma";
    assert!(
        header.contains(expected),
        "expected {expected:?} in the header: {header:?}\n{}",
        pty.screen_text()
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "three-tier bottom bar TUI exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn bottom_bar_separates_usage_and_cost_without_dots() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let priced_file = world.workspace.join("priced");
    let usage = |amount: f64| Step::Usage {
        used: 1_200,
        size: 200_000,
        cost: Some(CostSpec {
            amount,
            currency: "USD".into(),
        }),
    };
    let mut scenario = scenario();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("bottombar answer"),
            usage(0.0),
            Step::WaitFile {
                path: priced_file.display().to_string(),
                timeout_ms: Some(20_000),
            },
            usage(0.42),
            finish(),
        ],
    }];
    world.seed_fake_harness("lead", &scenario);
    let pty = spawn_tui(&world)?;
    pty.wait_for_text("Type a message to start the session", 10)
        .await?;
    pty.write_str("how much is it")?;
    pty.write(ENTER)?;
    pty.wait_for_text("ctx 1%", 10).await?;
    assert!(
        !bottom_line(&pty).contains("USD"),
        "a cost of nothing is shown:\n{}",
        pty.screen_text()
    );
    std::fs::write(&priced_file, "")?;
    pty.wait_for_text("0.42 USD", 10).await?;
    let bottom = bottom_line(&pty);
    assert!(
        bottom.contains("ctx 1%  0.42 USD") && !bottom.contains('·'),
        "usage and cost are not separated by plain space: {bottom:?}\n{}",
        pty.screen_text()
    );
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_long_message_hides_nothing_that_needs_attention() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let finish_file = world.workspace.join("finish");
    let mut scenario = scenario();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("first words"),
            Step::WaitFile {
                path: finish_file.display().to_string(),
                timeout_ms: Some(20_000),
            },
            finish(),
        ],
    }];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("lead", &scenario);
    let pty = spawn_sized_tui(&world, 60, 20)?;
    pty.wait_for_text("Type a message to start the session", 10)
        .await?;
    pty.write_str("begin\r")?;
    pty.wait_for_text("first words", 10).await?;
    pty.write_str("/deep-research which parser is fastest\r")?;
    pty.wait_for_text("1 queued", 5).await?;
    pty.write_str("/theme rainbow\r")?;
    pty.wait_for_text("No theme 'rainbow'", 5).await?;
    let bottom = bottom_line(&pty);
    assert!(
        bottom.contains("mode:Manual") && bottom.contains("1 queued"),
        "{}",
        pty.screen_text()
    );
    let words = pty
        .screen_text()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        words.contains("No theme 'rainbow' · auto, light, dark, 16-color, high-contrast"),
        "{}",
        pty.screen_text()
    );
    settle(4_500).await;
    pty.wait_for_text("No theme 'rainbow'", 1).await?;
    pty.write_str("\u{1b}[200~pasted\u{1b}[201~")?;
    wait_screen_clear(&pty, &["No theme 'rainbow'"], 5).await?;
    std::fs::write(&finish_file, "")?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
