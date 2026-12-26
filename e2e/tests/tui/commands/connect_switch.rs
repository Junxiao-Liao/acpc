use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::RpcErrorSpec;

use super::support::*;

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
    refusing.open_delay_ms = 1500;
    refusing.session_new_error = Some(RpcErrorSpec {
        code: -32603,
        message: "this harness refuses new sessions".into(),
        data: None,
    });
    seed_fake_harness_with_options(&world, "refusing", &refusing, false, false, None)?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, "echo(model-alpha): hello before the switch", 10).await?;

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    focus_row_down(&pty, "refusing", 6).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Switching", 5).await?;
    wait_screen(&pty, "harness refuses new sessions", 15).await?;
    assert_screen_absent(&pty, "Switching");
    assert_eq!(default_harness(&world).await?.as_deref(), Some("main"));

    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    type_line(&pty, "hello after the switch").await?;
    wait_screen(&pty, "echo(model-alpha): hello after the switch", 10).await?;
    exit_success(pty, "failed switch TUI").await?;
    Ok(())
}
