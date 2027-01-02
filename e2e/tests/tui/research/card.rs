use super::support::*;

const NEXT_QUESTION: &str = "How is it measured?";

fn waiting_worker(world: &AcpcWorld) -> Vec<PromptScript> {
    vec![script(vec![
        page_opened("open-1", PAGE, FACT),
        save(PAGE, FACT),
        wait_file(&world.path("worker-may-end")),
        text("It is 330 metres tall [p1]."),
        finish(),
    ])]
}

#[tokio::test]
async fn the_card_shows_the_work_and_then_the_report() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    checker(&mut agent, "1 yes");
    research_lead(&mut agent, reporting_lead("It is 330 metres tall [p1]."));
    researcher(&mut agent, WORKER_QUESTION, waiting_worker(&world));
    let pty = start_tui(&world, &agent).await?;

    send(&pty, COMMAND).await?;
    wait_screen(&pty, "1 source", 20).await?;
    for part in [
        "› how tall is the tower",
        "● Deep research · ",
        &format!("○ {NEXT_QUESTION}"),
        "example.com/tower",
        "Enter shows sources and activity",
        "Type to add to the research (Esc stops it)",
        "Workers",
        "● research",
    ] {
        assert_screen(&pty, part);
    }
    let screen = pty.screen_text();
    let lead = screen.find("● research").expect("research agent");
    let worker = screen.find("● worker-1").expect("worker");
    assert!(lead < worker, "{screen}");
    let chat: Vec<_> = screen
        .lines()
        .map(|line| line.split('│').next().unwrap_or_default())
        .collect();
    assert!(
        !chat
            .iter()
            .any(|line| line.contains(WORKER_QUESTION) || line.contains("acpc_delegate")),
        "{screen}"
    );

    pty.write(ENTER)?;
    wait_screen(&pty, "Sources 1", 5).await?;
    assert_screen(&pty, "The tower");
    assert_screen(&pty, PAGE);
    assert_screen_absent(&pty, "Report");
    pty.write(RIGHT)?;
    wait_screen(&pty, "worker-1  https", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Deep research · ", 5).await?;

    std::fs::write(world.path("worker-may-end"), "")?;
    wait_screen(&pty, "✓ Height of the tower", 20).await?;
    wait_screen(&pty, "1 source · ", 5).await?;
    for part in ["It is 330 metres tall [1].", "Enter opens the report"] {
        assert_screen(&pty, part);
    }
    wait_screen(&pty, "Workers  3 done", 5).await?;
    for part in ["Deep research", "not checked", "not supported"] {
        assert_screen_absent(&pty, part);
    }
    click_text(&pty, "Height of the tower")?;
    wait_screen(&pty, "checked by lead", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter opens the report", 5).await?;
    close(&world, pty).await
}

#[tokio::test]
async fn one_answer_allows_web_reading_for_the_whole_research() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    checker(&mut agent, "1 yes");
    let asks = |id: &str, url: &str| {
        Step::Permission(PermissionStep {
            id: id.into(),
            tool_call: Some(json!({
                "toolCallId":id,
                "title":format!("Fetch {url}"),
                "kind":"fetch",
                "rawInput":{"url":url},
            })),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("once".into()),
            ..PermissionStep::default()
        })
    };
    let steps = vec![
        asks("first", PAGE),
        asks("second", "https://example.org/height"),
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ];
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness("lead", &agent);
    let pty = spawn_tui(&world, (60, 20), &[], &[])?;
    wait_screen(&pty, READY, 10).await?;

    send(&pty, COMMAND).await?;
    wait_screen(&pty, "Allow web reading for this research", 20).await?;
    for part in [
        "Approval needed",
        "! Deep research",
        "Allow once",
        "Deny",
        "Esc Cancel",
    ] {
        assert_screen(&pty, part);
    }
    assert_screen_absent(&pty, "Enter shows");
    assert_screen_absent(&pty, "Middle");
    acpc_e2e::waiting::wait_until_early_answers_count().await;
    pty.write(RIGHT)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Web reading allowed for this research", 20).await?;
    wait_screen(&pty, "✓ Height of the tower", 20).await?;
    close(&world, pty).await
}
