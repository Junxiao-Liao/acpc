use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::RpcErrorSpec;

use super::support::*;
use tokio::net::TcpListener;

async fn default_harness(world: &AcpcWorld) -> anyhow::Result<Option<String>> {
    Ok(open_store(&world.data_dir)
        .await?
        .load_settings()
        .await?
        .lead_harness)
}

#[tokio::test]
async fn a_harness_that_cannot_take_over_does_not_become_the_default() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let echo = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "main", &echo, true, false, None)?;
    let mut refusing = echo.clone();
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    refusing.session_new_gate = Some(gate.local_addr()?);
    refusing.session_new_error = Some(RpcErrorSpec {
        code: -32603,
        message: "this harness refuses new sessions".into(),
        data: None,
    });
    seed_fake_harness_with_options(&world, "refusing", &refusing, false, false, None)?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    let first = "hello before the switch";
    send_and_wait_for_the_end(&pty, first, &format!("echo(model-alpha): {first}")).await?;

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    focus_row_down(&pty, "refusing", 6).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Switching", 5).await?;
    let gates = tokio::spawn(open_every_gate(gate));
    wait_screen(&pty, "harness refuses new sessions", 15).await?;
    wait_screen_clear(&pty, &["Switching"], 5).await?;
    assert_eq!(default_harness(&world).await?.as_deref(), Some("main"));

    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    type_line(&pty, "hello after the switch").await?;
    wait_screen(&pty, "echo(model-alpha): hello after the switch", 10).await?;
    exit_success(pty, "failed switch TUI").await?;
    gates.abort();
    Ok(())
}

#[tokio::test]
async fn saving_a_harness_keeps_its_command_and_variables() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let echo = generic_echo_scenario(&world);
    let scenario_file = world.write_harness_scenario("main", &echo);
    let arguments = [
        r"\\server\share\",
        r#"it's "so""#,
        "",
        r"a\\b c",
        r"C:\Tools",
    ];
    let variables = [
        ("ACPC_FAKE_SCENARIO_FILE", scenario_file.to_str()),
        ("JSON", Some(r#"{"a": 1, "b=c": 2}"#)),
        ("NO_PROXY", Some("localhost,127.0.0.1")),
        ("SPACES", Some("  two  ")),
    ]
    .map(|(name, value)| (name.to_owned(), value.unwrap_or_default().to_owned()));
    acpc_e2e::seed_harness(
        &world.data_dir,
        "main",
        &acpc_e2e::resolve_fake_acp_bin(),
        &arguments.map(String::from),
        &variables,
        true,
    )?;
    let stored =
        async || -> anyhow::Result<_> { open_store(&world.data_dir).await?.list_harnesses().await };
    let before = stored().await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    focus_row_down(&pty, "● main", 4).await?;
    pty.write_str("e")?;
    wait_screen(&pty, "Environment", 5).await?;
    pty.write(&DOWN.repeat(5))?;
    press_and_wait_for_text(&pty, RIGHT, "Consumer subscription").await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Saved main", 10).await?;
    exit_success(pty, "edited harness TUI").await?;
    let mut expected = before;
    for harness in expected.values_mut() {
        harness.consumer_subscription = true;
    }
    assert_eq!(stored().await?, expected);
    Ok(())
}
