use acpc_e2e::fake_acp_spec::FakeVersion;

use super::super::support::*;

const REPORT: &str = "FIRST-LINE of the report\n\n- **bold finding**\n- second finding";
const FOLDED: &str = "▸ helper: FIRST-LINE of the report (4 lines)";

fn seed(world: &AcpcWorld, lead: &Scenario, worker_steps: Vec<Step>) {
    let worker = worker_scenario(world, worker_steps);
    let main = main_scenario(world);
    let harnesses = [
        ("main", &main, true),
        ("lead", lead, false),
        ("worker", &worker, false),
    ];
    seed_harnesses(world, &harnesses);
}

const ARGUMENTS: [&str; 5] = [
    "--harness",
    "lead",
    "--worker",
    "worker",
    "--allow-automated-workers",
];

fn row_of(screen: &str, text: &str) -> anyhow::Result<u16> {
    let row = screen.lines().position(|line| line.contains(text));
    Ok(u16::try_from(row.with_context(|| {
        format!("{text:?} is missing:\n{screen}")
    })?)?)
}

#[tokio::test]
async fn a_report_is_folded_where_it_arrived_and_opens_by_key_and_click() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scripts = lead_scripts_single("read the parser", "lead-final");
    seed(
        &world,
        &lead_scenario(&world, scripts),
        vec![text(REPORT), finish()],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(&world, &ARGUMENTS, COLS)?;
    type_prompt(&pty, "fix the parser").await?;
    wait_screen(&pty, "lead-final", 15).await?;
    let screen = pty.screen_text();
    let folded = row_of(&screen, FOLDED)?;
    ensure!(folded < row_of(&screen, "lead-final")?, "{screen}");
    for hidden in ["read the parser", "bold finding"] {
        ensure!(
            !conversation_part(&screen).contains(hidden),
            "{hidden}: {screen}"
        );
    }

    pty.write(ALT_T)?;
    wait_screen(&pty, "▸ ▸ helper: FIRST-LINE", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "│  • bold finding", 5).await?;
    let opened = conversation_part(&pty.screen_text());
    ensure!(opened.matches("FIRST-LINE").count() == 1, "{opened}");
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["bold finding"], 5).await?;
    pty.write(ESC)?;
    settle(200).await;
    pty.write(&mouse_click(10, folded + 1))?;
    wait_screen(&pty, "│  • bold finding", 5).await?;
    pty.write(&mouse_click(10, folded + 1))?;
    wait_screen_clear(&pty, &["bold finding"], 5).await?;
    pty.write(CTRL_O)?;
    wait_screen(&pty, "│  • bold finding", 5).await?;
    pty.write(CTRL_O)?;
    wait_screen_clear(&pty, &["bold finding"], 5).await?;
    exit_success(pty, "folded report TUI").await?;

    let pty = spawn_tui(&world, &["--continue"], 60)?;
    wait_screen(&pty, "▸ helper: FIRST-LINE", 15).await?;
    ensure!(
        pty.screen_text().contains("(4 lines)"),
        "{}",
        pty.screen_text()
    );
    exit_success(pty, "resumed folded report TUI").await
}

#[tokio::test]
async fn a_report_does_not_split_an_answer_without_a_message_id() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answer_begun = world.path("answer-begun").display().to_string();
    let lead_steps = vec![
        delegate("helper", "read the parser"),
        text("Everything is **written"),
        Step::WriteFile {
            path: answer_begun.clone(),
            content: String::new(),
        },
        Step::Delay { ms: 1_500 },
        text(" in one piece** here."),
        finish(),
    ];
    let last_steps = vec![text("lead-final"), finish()];
    let mut lead = lead_scenario(&world, vec![script(lead_steps), script(last_steps)]);
    lead.version = FakeVersion::V1;
    let worker_steps = vec![
        Step::WaitFile {
            path: answer_begun,
            timeout_ms: Some(10_000),
        },
        text(REPORT),
        finish(),
    ];
    seed(&world, &lead, worker_steps);
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(&world, &ARGUMENTS, COLS)?;
    type_prompt(&pty, "fix the parser").await?;
    wait_screen(&pty, "lead-final", 15).await?;
    let screen = pty.screen_text();
    row_of(&screen, FOLDED)?;
    row_of(&screen, "Everything is written in one piece here.")?;
    exit_success(pty, "report during an answer TUI").await
}

#[tokio::test]
async fn the_report_of_a_failed_worker_is_marked() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scripts = lead_scripts_single("read the parser", "lead-final");
    let refusal = Step::Refuse(RpcErrorSpec {
        code: -32000,
        message: "the provider is overloaded".into(),
        data: None,
    });
    seed(&world, &lead_scenario(&world, scripts), vec![refusal]);
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(&world, &ARGUMENTS, COLS)?;
    type_prompt(&pty, "fix the parser").await?;
    wait_screen(&pty, "lead-final", 15).await?;
    row_of(&pty.screen_text(), "▸ helper × ")?;
    exit_success(pty, "failed report TUI").await
}
