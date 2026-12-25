use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    CostSpec, FakeModelSpec, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::tui_support::{ENTER, ESC, exit_tui, mouse_click, settle};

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
        COLS,
        ROWS,
    )
}

fn bottom_line(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .lines()
        .last()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn bottom_bar_compact_topology_has_no_offline_or_dot_noise() -> anyhow::Result<()> {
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
    let bottom = bottom_line(&pty);
    let expected = format!("lead:{SHORT_MODEL}→worker:model-beta");
    assert!(
        bottom.contains(&expected),
        "compact topology missing from bottom bar; expected {expected:?}: {bottom:?}\n{}",
        pty.screen_text()
    );
    for forbidden in [LONG_MODEL, "lead/", "[offline]", "[2-tier]", "Tiers", "·"] {
        assert!(
            !bottom.contains(forbidden),
            "bottom bar contains obsolete noise {forbidden:?}: {bottom:?}"
        );
    }
    let screen = pty.screen_text();
    assert!(
        !screen
            .lines()
            .any(|line| line.trim_start().starts_with("Tiers"))
            && !screen.contains("[2-tier]"),
        "topology remains duplicated in the welcome screen or header:\n{screen}"
    );

    let column = bottom
        .find("lead:")
        .map(|index| index as u16 + 1)
        .expect("topology click target");
    pty.write(&mouse_click(column, ROWS))?;
    pty.wait_for_text("Topology", 5).await?;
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
async fn bottom_bar_three_tier_topology_preserves_lead_middle_worker_order() -> anyhow::Result<()> {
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
    let bottom = bottom_line(&pty);
    let expected = "lead:model-alpha→middle:model-beta→worker:model-gamma";
    assert!(
        bottom.contains(expected),
        "three-tier compact topology mismatch; expected {expected:?}: {bottom:?}\n{}",
        pty.screen_text()
    );
    for forbidden in ["[offline]", "[3-tier]", "Tiers", "·"] {
        assert!(
            !bottom.contains(forbidden),
            "three-tier bottom bar contains obsolete noise {forbidden:?}: {bottom:?}"
        );
    }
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
    let mut scenario = scenario();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("bottombar answer"),
            Step::Usage {
                used: 1_200,
                size: 200_000,
                cost: Some(CostSpec {
                    amount: 0.42,
                    currency: "USD".into(),
                }),
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("lead", &scenario);
    let pty = spawn_tui(&world)?;
    pty.wait_for_text("Type a message to start the session", 10)
        .await?;
    pty.write_str("how much is it")?;
    pty.write(ENTER)?;
    pty.wait_for_text("0.4200 USD", 10).await?;
    let bottom = bottom_line(&pty);
    assert!(
        bottom.contains("ctx 1200/200000  0.4200 USD") && !bottom.contains('·'),
        "usage and cost are not separated by plain space: {bottom:?}\n{}",
        pty.screen_text()
    );
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}
