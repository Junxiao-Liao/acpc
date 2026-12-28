use acpc_e2e::bridge_host::{BridgedWork, FakeBridgeHost};
use acpc_e2e::interactive::{InteractiveRun, wait_for_file};
use acpc_e2e::orchestration_support::research::*;
use acpc_e2e::tui_support::{assert_screen, assert_screen_absent, exit_tui, wait_screen};

use super::support::spawn_tui;
use uuid::Uuid;

const FIRST_PROMPT: &str = "first prompt";
const REPORT_LINES: [&str; 2] = [
    "It is 330 metres tall [1].",
    "It is still 330 metres tall [1].",
];

fn agent_that_is_busy_first(world: &AcpcWorld) -> Scenario {
    let mut agent = harness(world, "lead");
    checker(&mut agent, "1 yes");
    agent.prompts_by_task.insert(
        FIRST_PROMPT.into(),
        vec![script(vec![
            mark(&world.path("busy")),
            wait_file(&world.path("may-end")),
            text("first answer"),
            finish(),
        ])],
    );
    research_lead(
        &mut agent,
        vec![script(vec![
            set_plan("open"),
            page_opened("open", PAGE, FACT),
            save(PAGE, FACT),
            publish("It is 330 metres tall [p1]."),
            finish(),
        ])],
    );
    agent.prompts_by_task.insert(
        task_of_continued_run(&[]),
        vec![script(vec![
            publish("It is still 330 metres tall [p1]."),
            finish(),
        ])],
    );
    agent
}

fn assert_offers_research(work: &BridgedWork) {
    let offered = &work.registration["capabilities"];
    let offered = offered.as_array().expect("capabilities");
    assert!(offered.contains(&json!("deep_research")), "{offered:?}");
}

async fn ask(work: &mut BridgedWork, body: Value) -> anyhow::Result<Value> {
    let mut message = json!({"type":"submit_prompt"});
    for (name, value) in body.as_object().expect("message fields") {
        message[name] = value.clone();
    }
    work.request(message).await
}

async fn wait_part(work: &mut BridgedWork, part: &str) -> anyhow::Result<Value> {
    let message = work
        .wait_for(&format!("the research {part}"), |message| {
            message["event"]["update"]["sessionUpdate"] == "research_update"
                && message["event"]["update"]["part"] == part
        })
        .await?;
    Ok(message["event"]["update"].clone())
}

async fn research_from_afar(world: &AcpcWorld, work: &mut BridgedWork) -> anyhow::Result<()> {
    wait_for_file(&world.path("busy"), 10).await?;
    let research = json!({"text":QUESTION,"research":{"depth":"deep"}});
    let queued = ask(work, research).await?;
    assert_eq!(queued["ok"], true, "{queued}");
    let turn = &queued["payload"]["turn_id"];
    let waiting = work
        .wait_for("the waiting research", |message| {
            message["event"]["kind"] == "prompt_queued" && &message["event"]["turn_id"] == turn
        })
        .await?;
    assert_eq!(waiting["event"]["research"], json!({"depth":"deep"}));
    std::fs::write(world.path("may-end"), "")?;
    assert_eq!(wait_part(work, "passage").await?["id"], "p1");
    assert_eq!(&wait_part(work, "report").await?["turn_id"], turn);
    assert_eq!(wait_part(work, "end").await?["reason"], "completed");

    let not_a_run = json!({"depth":"standard","continues":Uuid::new_v4()});
    let refused = ask(work, json!({"text":QUESTION,"research":not_a_run})).await?;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(
        refused["payload"]["error"],
        "There is no earlier research in this conversation."
    );
    let earlier = json!({"depth":"standard","continues":turn});
    let continued = ask(work, json!({"text":"","research":earlier})).await?;
    assert_eq!(continued["ok"], true, "{continued}");
    assert_eq!(wait_part(work, "end").await?["reason"], "completed");
    Ok(())
}

#[tokio::test]
async fn a_remote_research_shows_its_card_in_the_terminal() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("lead", &agent_that_is_busy_first(&world));
    let host = FakeBridgeHost::bind().await?;
    let bridge = [
        "--remote-control",
        &host.origin,
        "--remote-control-token",
        "remote",
    ];
    let pty = spawn_tui(&world, &bridge)?;
    let mut work = host.register_work().await?;
    assert_offers_research(&work);
    wait_screen(&pty, "Type a message", 10).await?;

    ask(&mut work, json!({"text":FIRST_PROMPT})).await?;
    research_from_afar(&world, &mut work).await?;
    wait_screen(&pty, "Enter opens the report", 10).await?;
    assert_screen(&pty, &format!("› {QUESTION}"));
    for line in REPORT_LINES {
        wait_screen(&pty, line, 10).await?;
    }
    assert_screen_absent(&pty, "acpc_research");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    Ok(())
}

#[tokio::test]
async fn a_remote_research_prints_its_report_in_a_plain_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("lead", &agent_that_is_busy_first(&world));
    let host = FakeBridgeHost::bind().await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--remote-control", &host.origin])
        .args(["--remote-control-token", "remote"]);
    let mut run = InteractiveRun::spawn(command)?;
    let mut work = host.register_work().await?;
    assert_offers_research(&work);

    ask(&mut work, json!({"text":FIRST_PROMPT})).await?;
    research_from_afar(&world, &mut work).await?;
    for line in REPORT_LINES {
        run.wait_stdout_text(line, 10).await?;
    }
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    Ok(())
}
