use super::support::*;

const BACK_TAB: &[u8] = b"\x1b[Z";

#[tokio::test]
async fn a_choice_that_could_not_be_saved_is_reported() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    connect(&world.data_dir)
        .await?
        .execute(
            "CREATE TRIGGER refuse_settings BEFORE UPDATE ON local_settings \
             BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
            (),
        )
        .await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    pty.write(BACK_TAB)?;
    wait_screen(&pty, "The mode applies here but was not saved", 5).await?;
    assert_screen(&pty, "the disk is full");

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "worker", 6).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "worker was not saved as the default", 5).await?;
    assert_screen(&pty, "the disk is full");
    exit_success(pty, "refused saves TUI").await?;
    Ok(())
}
