use acpc_e2e::fake_acp_spec::{PromptScript, Step, finish, text};
use acpc_e2e::interactive::wait_for_file;

use crate::commands::support::*;

#[tokio::test]
async fn a_harness_chosen_while_the_agent_works_answers_the_next_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    let held = PromptScript {
        expect_text: Some("start".into()),
        ack: None,
        steps: vec![
            Step::WriteFile {
                path: world.path("started").display().to_string(),
                content: "started".into(),
            },
            Step::WaitFile {
                path: world.path("go-on").display().to_string(),
                timeout_ms: Some(20_000),
            },
            text("the first answer"),
            finish(),
        ],
    };
    scenario.prompts.insert(0, held);
    seed_python_trio(&world, &scenario)?;
    let mut lead = generic_echo_scenario(&world);
    lead.prompts[0].steps = vec![text("the lead answers"), finish()];
    seed_fake_harness_with_options(&world, "lead", &lead, false, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "start").await?;
    wait_for_file(&world.path("started"), 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (3)", 5).await?;
    focus_row_down(&pty, "lead", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "lead from the next turn", 6).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, "(next: lead)", 5).await?;
    std::fs::write(world.path("go-on"), "")?;
    wait_screen(&pty, "Switched main → lead", 10).await?;
    wait_screen_clear(&pty, &["(next:"], 5).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, "the lead answers", 10).await?;
    exit_success(pty, "switch while working TUI").await?;
    Ok(())
}
