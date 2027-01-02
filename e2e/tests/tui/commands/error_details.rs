use acpc_e2e::fake_acp_spec::RpcErrorSpec;

use super::support::*;

const REASON_START: &str = "the provider rejected the request";
const REASON_END: &str = "END-OF-REASON";
const LONGER_THAN_A_NOTICE_STAYS_MILLIS: u64 = 5_000;

#[tokio::test]
async fn a_clipped_error_stays_readable_in_the_transcript() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    scenario.session_new_error = Some(RpcErrorSpec {
        code: -32000,
        message: format!(
            "{REASON_START} because the workspace quota for this billing period is used up and no other project may be charged for it, please ask the administrator to raise it {REASON_END}"
        ),
        data: None,
    });
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, REASON_END, 10).await?;
    wait_screen_clear(&pty, &["Connecting"], 10).await?;
    let shown = pty.screen_text().matches(REASON_START).count();
    anyhow::ensure!(shown == 1, "shown {shown} times:\n{}", pty.screen_text());
    settle(LONGER_THAN_A_NOTICE_STAYS_MILLIS).await;
    assert_screen(&pty, REASON_START);
    assert_screen(&pty, REASON_END);
    exit_success(pty, "error details TUI").await?;
    Ok(())
}
