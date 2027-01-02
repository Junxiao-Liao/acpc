use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use acpc_e2e::db_fixtures::open_store;

use super::support::*;
use tokio::net::TcpListener;

const BACK_TAB: &[u8] = b"\x1b[Z";

#[tokio::test]
async fn a_choice_that_could_not_be_saved_is_reported() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    scenario.session_new_gate = Some(gate.local_addr()?);
    seed_python_trio(&world, &scenario)?;
    open_store(&world.data_dir)
        .await?
        .set_model_effort("worker", DEFAULT_MODEL_EFFORT_KEY, "high")
        .await?;
    let connection = connect(&world.data_dir).await?;
    for change in [
        "UPDATE ON local_settings",
        "INSERT ON harness_model_effort",
        "UPDATE ON harness_model_effort",
    ] {
        let name = change.replace(' ', "_");
        connection
            .execute(
                format!(
                    "CREATE TRIGGER refuse_{name} BEFORE {change} \
                     BEGIN SELECT RAISE(ABORT, 'the disk is full'); END"
                ),
                (),
            )
            .await?;
    }
    drop(connection);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    pty.write(BACK_TAB)?;
    wait_screen(&pty, "The mode applies here but was not saved", 5).await?;
    assert_screen(&pty, "the disk is full");

    type_line(&pty, "/theme light").await?;
    wait_screen(&pty, "The theme applies here but was not saved", 5).await?;
    wait_screen(&pty, "Connecting to main", 5).await?;
    let gates = tokio::spawn(open_every_gate(gate));
    wait_screen(&pty, COMPOSER, 10).await?;
    assert_screen(&pty, "The theme applies here but was not saved");
    assert_screen(&pty, "The mode applies here but was not saved");

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "worker", 6).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "worker was not saved as the default", 5).await?;
    assert_screen(&pty, "the disk is full");

    pty.write_str("e")?;
    wait_screen(&pty, "Environment", 5).await?;
    pty.write(&DOWN.repeat(5))?;
    press_and_wait_for_text(&pty, RIGHT, "API key or local").await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Saved worker (the effort was not saved", 10).await?;
    exit_success(pty, "refused saves TUI").await?;
    gates.abort();
    Ok(())
}
