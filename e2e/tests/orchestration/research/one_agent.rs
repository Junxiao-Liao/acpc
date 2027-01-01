use acpc_e2e::orchestration_support::research::*;

async fn research_alone(world: &AcpcWorld, times: &[(&str, &str)]) -> Completed {
    let mut command = research_alone_command(world, COMMAND, &["--allow-web"]);
    command.envs(times.iter().copied());
    Box::pin(run_capture(&mut command, 30)).await
}

fn searching_and_writing() -> Vec<PromptScript> {
    vec![script(vec![
        set_plan("open"),
        page_opened("open-1", PAGE, &format!("Facts\n\n{FACT} Built in 1889.")),
        Step::Delay { ms: 1_200 },
        save(PAGE, FACT),
        refused_call(
            "delegate",
            json!({"tasks":[{"task":WORKER_QUESTION}]}),
            "refused",
        ),
        set_plan("answered"),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ])]
}

#[tokio::test]
async fn on_one_tier_one_agent_researches_and_a_fresh_one_checks_the_citations() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(&mut agent, searching_and_writing());
    checker(&mut agent, "1 yes");
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research_alone(&world, &[]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.stdout.contains("It is 330 metres tall [1]."));
    let rows = records(&world, "lead");
    let refused = answers(&rows, "refused");
    assert_eq!(
        refused,
        [json!(
            "this research has no workers; research the question yourself"
        )]
    );
    let asked: Vec<_> = rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str())
        .collect();
    assert_eq!(asked.len(), 2, "{asked:#?}");
    assert_eq!(check_tasks(&world, "lead").len(), 1);
}

#[tokio::test]
async fn an_agent_working_alone_is_told_when_the_time_for_new_research_is_over() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(&mut agent, searching_and_writing());
    checker(&mut agent, "1 yes");
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research_alone(&world, &[("ACPC_RESEARCH_NEW_WORK_SECS", "1")]).await;

    assert!(completed.success(), "{}", completed.stderr);
    let saved = answers(&records(&world, "lead"), "saved");
    let saved = saved[0].as_str().expect("an answer with a note");
    assert!(
        saved.ends_with(prompt_file("research/time_nearly_up.md").trim()),
        "{saved}"
    );
}
