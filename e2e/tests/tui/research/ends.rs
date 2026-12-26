use super::support::*;

const CONTINUE_WITH: &str = "<user_task>Count the antenna too</user_task>";

fn stopped_lead() -> Vec<PromptScript> {
    vec![script(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ])]
}

#[tokio::test]
async fn a_stopped_research_goes_on_from_its_card() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    checker(&mut agent, "1 yes");
    research_lead(&mut agent, stopped_lead());
    agent.prompts_by_task.insert(
        "Count the antenna too".into(),
        vec![script(vec![
            publish("It is 330 metres tall [p1]."),
            finish(),
        ])],
    );
    let pty = start_tui(&world, &agent).await?;
    send(&pty, COMMAND).await?;
    wait_screen(&pty, "1 source", 20).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "⊘ Research stopped · 0:", 20).await?;
    let hint = "/deep-research --continue goes on from here";
    assert_screen(&pty, hint);
    assert_screen(&pty, "Enter shows sources and activity");
    assert_screen_absent(&pty, "Turn cancelled");

    send(&pty, &format!("/deep-research --continue {CONTINUE_WITH}")).await?;
    wait_screen(&pty, "✓ Height of the tower", 20).await?;
    assert_screen(&pty, "Research stopped");
    assert_screen_absent(&pty, hint);
    assert_screen_absent(&pty, "↳ ⊘ research");
    pty.write(ENTER)?;
    wait_screen(&pty, "Sources 1", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter opens the report", 5).await?;
    close(&world, pty).await
}

#[tokio::test]
async fn a_research_stopped_while_it_checks_keeps_its_report() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    agent.prompts = vec![script(vec![Step::WaitCancel, finish()])];
    research_lead(
        &mut agent,
        vec![script(vec![
            page_opened("open", PAGE, FACT),
            save(PAGE, FACT),
            publish("It is 330 metres tall [p1]."),
            finish(),
        ])],
    );
    let pty = start_tui(&world, &agent).await?;
    send(&pty, COMMAND).await?;
    wait_screen(&pty, "Checking the citations", 20).await?;
    wait_screen(&pty, "Type a message", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "✓ Height of the tower", 20).await?;
    for part in [
        "Research stopped",
        "1 of 1 citations not checked",
        "Enter opens the report",
    ] {
        assert_screen(&pty, part);
    }
    assert_screen_absent(&pty, "--continue");
    pty.write(ENTER)?;
    wait_screen(&pty, "No citation was checked.", 5).await?;
    assert_screen_absent(&pty, "citations not checked");
    pty.write(ESC)?;
    wait_screen(&pty, "Enter opens the report", 5).await?;
    close(&world, pty).await
}

#[tokio::test]
async fn a_research_without_a_report_says_why() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let refused = "The proxy refused every search (403).";
    let no_web = call("publish_report", json!({"no_web_access":refused}), "no web");
    research_lead(&mut agent, vec![script(vec![no_web, finish()])]);
    let crash = vec![Step::Exit { code: 9 }];
    agent
        .prompts_by_task
        .insert("crash".into(), vec![script(crash)]);
    let mut slow = stopped_lead();
    slow.push(script(vec![
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]));
    agent.prompts_by_task.insert("slow".into(), slow);
    world.seed_fake_harness("lead", &agent);
    let times = [
        ("ACPC_RESEARCH_NEW_WORK_SECS", "3"),
        ("ACPC_RESEARCH_END_SECS", "5"),
    ];
    let pty = spawn_tui(&world, (120, 36), &[], &times)?;
    wait_screen(&pty, READY, 10).await?;

    send(&pty, COMMAND).await?;
    wait_screen(&pty, "× No web access", 20).await?;
    assert_screen(&pty, refused);
    assert_screen_absent(&pty, "Enter shows");
    send(&pty, "/deep-research crash").await?;
    wait_screen(&pty, "× Research failed", 20).await?;
    assert_screen(&pty, "exited with code 9");
    send(&pty, "/deep-research slow").await?;
    wait_screen(&pty, "⊘ Time limit reached", 30).await?;
    let hint = "--continue goes on from here";
    assert_eq!(pty.screen_text().matches(hint).count(), 1);
    close(&world, pty).await
}
