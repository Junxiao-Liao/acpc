use super::support::*;

const ADDED: &str = "Only count the tower itself";
const LATER: &str = "thanks";

fn writing_lead(world: &AcpcWorld) -> Vec<PromptScript> {
    vec![script(vec![
        page_opened("open", PAGE, FACT),
        wait_file(&world.path("lead-may-go-on")),
        save(PAGE, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ])]
}

#[tokio::test]
async fn a_research_waits_for_the_answer_before_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    checker(&mut agent, "1 yes");
    research_lead(&mut agent, writing_lead(&world));
    agent.prompts_by_task.insert(
        "hello".into(),
        vec![
            script(vec![
                text("Hello. "),
                wait_file(&world.path("answer-may-end")),
                text("How can I help?"),
                finish(),
            ]),
            script(vec![text("You are welcome."), finish()]),
        ],
    );
    let pty = start_tui(&world, &agent).await?;
    send(&pty, "hello").await?;
    wait_screen(&pty, "Hello.", 20).await?;
    send(&pty, COMMAND).await?;
    wait_screen(&pty, "1 queued", 5).await?;
    send(&pty, LATER).await?;
    wait_screen(&pty, "2 queued", 5).await?;
    for waiting in [QUESTION, LATER] {
        assert_screen(&pty, &format!("◌ {waiting}"));
    }
    assert_screen_absent(&pty, "Deep research");
    std::fs::write(world.path("answer-may-end"), "")?;

    wait_screen(&pty, "Deep research · ", 20).await?;
    let screen = pty.screen_text();
    let answer = screen.find("How can I help?").expect("answer");
    let question = screen.find(QUESTION).expect("question");
    let later = screen.find(LATER).expect("waiting prompt");
    assert!(answer < question && question < later, "{screen}");
    let asked = format!("› {QUESTION}");
    assert_eq!(screen.matches(&asked).count(), 1, "{screen}");
    assert!(!screen.contains(&format!("◌ {QUESTION}")), "{screen}");

    send(&pty, ADDED).await?;
    wait_screen(&pty, &format!("› {ADDED}"), 10).await?;
    std::fs::write(world.path("lead-may-go-on"), "")?;
    wait_screen(&pty, "✓ Height of the tower", 20).await?;
    assert_screen(&pty, ADDED);
    wait_screen(&pty, "You are welcome.", 20).await?;
    let screen = pty.screen_text();
    let places = ["✓ Height of the tower", LATER, "You are welcome."].map(|part| screen.find(part));
    assert!(places.is_sorted(), "{screen}");
    let told = records(&world, "lead")
        .iter()
        .any(|row| row["kind"] == "saved" && row["text"].to_string().contains(ADDED));
    assert!(told);
    close(&world, pty).await
}

#[tokio::test]
async fn a_command_without_a_question_is_kept_for_completion() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    agent.controls.available_commands =
        vec![json!({"name":"deep-research","description":"Own research of the harness"})];
    agent.prompts = vec![script(vec![text("I got {{prompt_text}}"), finish()])];
    let pty = start_tui(&world, &agent).await?;
    pty.write(b"/deep")?;
    wait_screen(&pty, "/deep-research [--deep] <question>", 5).await?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["<question>"], 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "usage: /deep-research", 5).await?;
    assert_screen(&pty, "▸ /deep-research");
    for _ in "/deep-research ".chars() {
        pty.write(b"\x7f")?;
        settle(30).await;
    }
    send(&pty, "/lead:deep-research the tower").await?;
    wait_screen(&pty, "I got /deep-research the tower", 20).await?;
    assert_screen_absent(&pty, "Deep research");
    close(&world, pty).await
}
