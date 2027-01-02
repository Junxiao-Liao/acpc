use super::support::*;
use acpc_e2e::db_fixtures::{scalar_count, set_approval_mode};

const FINAL: &str = "lead-final: looked around";
const WARNINGS: &str = "SELECT count(*) FROM session_events WHERE payload LIKE '%no mode as strict as Manual: in ''Code''%'";

async fn warnings_about_a_limited_worker(chosen_mode: &str) -> anyhow::Result<i64> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        vec![
            script(vec![
                lead_usage(),
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":"look around","denied_tools":["edit"]}]}),
                    ..McpCallStep::default()
                }),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                lead_usage(),
                text(FINAL),
                finish(),
            ]),
        ],
    );
    let mut worker = worker_scenario(&world, vec![text("saw it"), finish()]);
    worker.controls.modes = [("accept-edits", "Code"), ("bypass", "Bypass Permissions")]
        .map(|(value, name)| FakeOptionSpec {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
        })
        .into();
    worker.controls.current_mode = "accept-edits".into();
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    set_approval_mode(&world.data_dir, chosen_mode).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "look around").await?;
    wait_for_the_end_with(&pty, FINAL).await?;
    exit_success(pty, "mode warning TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    scalar_count(&world.data_dir, WARNINGS).await
}

#[tokio::test]
async fn a_worker_is_only_called_too_free_for_the_mode_the_person_chose() -> anyhow::Result<()> {
    let (edits_allowed, manual) = tokio::try_join!(
        warnings_about_a_limited_worker("allow_edits"),
        warnings_about_a_limited_worker("manual"),
    )?;
    assert_eq!(edits_allowed, 0, "the person never chose Manual");
    assert_eq!(manual, 1, "the worker may act without asking");
    Ok(())
}
