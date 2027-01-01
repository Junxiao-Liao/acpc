use crate::candidates::support::{limit, save_limits};
use acpc_e2e::orchestration_support::research::*;

fn finished_file(world: &AcpcWorld, task: &str) -> String {
    world
        .path(&format!("finished {task}"))
        .display()
        .to_string()
}

fn quick_researcher(world: &AcpcWorld, task: &str) -> Vec<PromptScript> {
    vec![script(vec![
        text(format!("{task} has an answer")),
        Step::WriteFile {
            path: finished_file(world, task),
            content: "answered".into(),
        },
        finish(),
    ])]
}

fn batch(tasks: &[String]) -> Value {
    let tasks: Vec<_> = tasks.iter().map(|task| json!({"task":task})).collect();
    json!({"tasks":tasks})
}

fn after_all_finished(world: &AcpcWorld, tasks: &[String]) -> Vec<Step> {
    tasks
        .iter()
        .map(|task| Step::WaitFile {
            path: finished_file(world, task),
            timeout_ms: Some(10_000),
        })
        .chain([Step::Delay { ms: 1_000 }])
        .collect()
}

#[tokio::test]
async fn a_run_has_three_workers_at_once_and_eight_in_total() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let tasks: Vec<String> = (1..=8).map(|number| format!("question {number}")).collect();
    let mut first = vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        refused_call("delegate", batch(&tasks[..4]), "refused"),
    ];
    for round in tasks.chunks(3) {
        first.push(call("delegate", batch(round), "delegate"));
        first.extend(after_all_finished(&world, round));
    }
    first.extend([
        refused_call(
            "delegate",
            json!({"tasks":[{"task":"question 9"}]}),
            "refused",
        ),
        finish(),
    ]);
    research_lead(
        &mut agent,
        vec![
            script(first),
            script(vec![publish("It is 330 metres tall [p1]."), finish()]),
        ],
    );
    for task in &tasks {
        researcher(&mut agent, task, quick_researcher(&world, task));
    }
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    let refused = answers(&records(&world, "lead"), "refused");
    let refused: Vec<_> = refused.iter().filter_map(Value::as_str).collect();
    assert_eq!(refused.len(), 2);
    assert!(
        refused[0].starts_with("active child limit reached (0/3)"),
        "{refused:?}"
    );
    assert!(
        refused[1].starts_with("worker limit of this research reached (8/8)"),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_plan_has_twelve_questions_and_a_run_sixty_passages() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let questions: Vec<_> = (1..=13)
        .map(|number| json!({"text":format!("Question {number}?"),"state":"open"}))
        .collect();
    let numbered = |number: usize| passage(PAGE, &format!("Fact number {number}."));
    let mut steps = vec![
        refused_call("set_plan", json!({"questions":questions}), "refused"),
        page_opened("open", PAGE, "Fact number 1."),
    ];
    steps.extend((1..=60).map(|number| call("save_passage", numbered(number), "saved")));
    steps.extend([
        refused_call("save_passage", numbered(61), "refused"),
        call("save_passage", numbered(1), "again"),
        publish("There are many facts [p60]."),
        finish(),
    ]);
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    let rows = records(&world, "lead");
    assert_eq!(
        answers(&rows, "refused"),
        [
            "a plan has at most 12 questions (got 13)",
            "all 60 passages of this research are saved; write the report from them",
        ]
    );
    assert_eq!(answers(&rows, "again")[0]["id"], "p1");
    assert_eq!(
        parts(&events(&world, &completed).await, "passage").len(),
        60
    );
}

#[tokio::test]
async fn new_work_stops_before_the_run_ends() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                save(PAGE, FACT),
                call(
                    "delegate",
                    json!({"tasks":[{"task":WORKER_QUESTION,"timeout_secs":600}]}),
                    "delegate",
                ),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "timed out after".into(),
                },
                Step::Delay { ms: 1_500 },
                refused_call(
                    "delegate",
                    json!({"tasks":[{"task":"one more"}]}),
                    "refused",
                ),
                publish("It is 330 metres tall [p1]."),
                finish(),
            ]),
        ],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![script(vec![Step::WaitCancel, finish()])],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research_with_times(
        &world,
        &["--allow-web"],
        &[("ACPC_RESEARCH_NEW_WORK_SECS", "3")],
    )
    .await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_eq!(
        answers(&records(&world, "lead"), "refused"),
        [prompt_file("research/time_nearly_up.md").trim()]
    );
}

async fn run_into_the_end(steps: Vec<Step>) -> (Completed, Vec<Value>) {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut first = vec![page_opened("open", PAGE, FACT), save(PAGE, FACT)];
    first.extend(steps);
    first.extend([Step::WaitCancel, finish()]);
    research_lead(&mut agent, vec![script(first)]);
    world.seed_fake_harness_as("lead", &agent, true);
    let completed =
        research_with_times(&world, &["--allow-web"], &[("ACPC_RESEARCH_END_SECS", "2")]).await;
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    let events = events(&world, &completed).await;
    (completed, events)
}

#[tokio::test]
async fn a_report_published_before_the_time_limit_is_written() {
    for draft in [
        publish("It is 330 metres tall [p1]."),
        publish_in_vain("It is 330 metres tall [p1][p7]."),
    ] {
        let (completed, events) = run_into_the_end(vec![draft]).await;
        assert!(completed.success(), "{}", completed.stderr);
        assert!(
            completed
                .stdout
                .contains("*No citation was checked.*\n\nIt is 330 metres tall [1].\n")
        );
        assert_eq!(parts(&events, "end")[0]["reason"], "time_limit");
    }
}

#[tokio::test]
async fn a_run_without_a_report_says_that_the_time_was_up() {
    let (completed, events) = run_into_the_end(Vec::new()).await;
    assert_eq!(completed.code, Some(1));
    assert!(completed.stdout.is_empty(), "{}", completed.stdout);
    assert!(
        completed.stderr.contains("Error: Time limit reached"),
        "{}",
        completed.stderr
    );
    assert_eq!(parts(&events, "end")[0]["reason"], "time_limit");
    assert!(parts(&events, "report").is_empty());
    assert_eq!(events.last().expect("events")["kind"], "prompt_finished");
}

#[tokio::test]
async fn a_limit_of_one_agent_does_not_block_a_run() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut lead = reporting_lead("It is 330 metres tall [p1].");
    let repair = publish("It is about 330 metres tall [p1].");
    lead.push(script(vec![repair, finish()]));
    research_lead(&mut agent, lead);
    researcher(&mut agent, WORKER_QUESTION, finding_researcher());
    checker(&mut agent, "1 no");
    world.seed_fake_harness_as("lead", &agent, true);
    save_limits(&world, vec![limit("lead", None, 1)]).await?;

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert!(
        completed
            .stdout
            .contains("It is about 330 metres tall [1!]."),
        "{}",
        completed.stdout
    );
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    Ok(())
}

#[tokio::test]
async fn a_worker_that_had_to_wait_still_gets_its_whole_time() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let tasks = ["first question", "second question", "last question"].map(str::to_owned);
    research_lead(
        &mut agent,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                save(PAGE, FACT),
                call("delegate", batch(&tasks), "delegate"),
                finish(),
            ]),
            script(vec![finish()]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "the late answer".into(),
                },
                publish("It is 330 metres tall [p1]."),
                finish(),
            ]),
        ],
    );
    let [first, second, last] = &tasks;
    for task in [first, second] {
        let steps = vec![Step::Delay { ms: 3_000 }, text("no answer"), finish()];
        researcher(&mut agent, task, vec![script(steps)]);
    }
    let late = vec![Step::Delay { ms: 3_000 }, text("the late answer"), finish()];
    researcher(&mut agent, last, vec![script(late)]);
    world.seed_fake_harness_as("lead", &agent, true);
    save_limits(&world, vec![limit("lead", None, 2)]).await?;

    let completed = research_with_times(
        &world,
        &["--allow-web"],
        &[
            ("ACPC_RESEARCH_NEW_WORK_SECS", "5"),
            ("ACPC_RESEARCH_END_SECS", "30"),
        ],
    )
    .await;

    assert!(completed.success(), "{}", completed.stderr);
    let events = events(&world, &completed).await;
    assert_eq!(parts(&events, "end")[0]["reason"], "completed");
    Ok(())
}
