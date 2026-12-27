use acpc_core::TierCandidate;

use crate::candidates::support::{candidate, model, save_candidates};
use acpc_e2e::orchestration_support::research::*;

const WRONG: &str = "It is 400 metres tall [p1].";
const RIGHT: &str = "It is 330 metres tall [p1].";
const BUILT: &str = "It was finished in 1889 [p2].";
const BUILT_FACT: &str = "The tower was finished in 1889.";
const REASON: &str = "The passage says 330 metres.";

fn saved_facts() -> Vec<Step> {
    vec![
        page_opened("open", PAGE, &format!("{FACT}\n{BUILT_FACT}")),
        save(PAGE, FACT),
        save(PAGE, BUILT_FACT),
    ]
}

fn two_paragraphs(first: &str) -> String {
    format!("{first}\n\n{BUILT}")
}

fn first_check() -> String {
    check_task(
        &[("p1", FACT), ("p2", BUILT_FACT)],
        &[
            ("", "It is 400 metres tall", "", &["p1"]),
            ("", "It was finished in 1889", "", &["p2"]),
        ],
    )
}

fn second_check(text: &str) -> String {
    check_task(&[("p1", FACT)], &[("", text, "", &["p1"])])
}

fn says(answer: &str) -> Vec<Step> {
    vec![text(answer), finish()]
}

fn answer_cut_into(before: &str, after: &str) -> String {
    let kept = 32 * 1024 - "[earlier text omitted]\n".len();
    format!(
        "{}\n{before}{after}{}",
        "thinking ".repeat(100),
        "x".repeat(kept - after.len())
    )
}

fn repairs_with(steps: Vec<Step>) -> PromptScript {
    let problems = format!("- \"It is 400 metres tall\" [p1]: {REASON}");
    let prompt = prompt_file("research/repair.md").replace("{{problems}}", &problems);
    let mut all = vec![Step::ExpectPromptContains {
        text: prompt.trim().to_owned(),
    }];
    all.extend(steps);
    script(all)
}

fn lead_with_an_unsupported_statement(world: &AcpcWorld, repair: Vec<Step>) -> Scenario {
    let mut agent = harness(world, "lead");
    let mut first = saved_facts();
    first.extend([publish(&two_paragraphs(WRONG)), finish()]);
    research_lead(&mut agent, vec![script(first), repairs_with(repair)]);
    answer_check(
        &mut agent,
        &first_check(),
        says(&format!("1 no {REASON}\n2 yes")),
    );
    agent
}

async fn finished(world: &AcpcWorld, agent: &Scenario) -> (Completed, Vec<Value>) {
    world.seed_fake_harness_as("lead", agent, true);
    let completed = research(world, &["--allow-web"]).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(world, "lead").0]);
    let events = events(world, &completed).await;
    (completed, events)
}

fn states(events: &[Value]) -> Vec<Value> {
    citations(events)
        .into_iter()
        .map(|citation| citation["state"].clone())
        .collect()
}

#[tokio::test]
async fn an_unsupported_statement_is_repaired_once_and_only_it_is_checked_again() {
    let world = AcpcWorld::new();
    let mut agent =
        lead_with_an_unsupported_statement(&world, vec![publish(&two_paragraphs(RIGHT)), finish()]);
    let again = second_check("It is 330 metres tall");
    answer_check(&mut agent, &again, says("1. Yes."));

    let (completed, events) = finished(&world, &agent).await;

    assert_eq!(
        completed.stdout,
        format!(
            "# Height of the tower\n\nIt is 330 metres tall [1].\n\nIt was finished in 1889 [1].\n\n## Sources\n\n1. [The tower]({PAGE})\n"
        )
    );
    assert_eq!(check_tasks(&world, "lead"), [first_check(), again]);
    assert_eq!(
        steps(&events),
        ["research", "write", "check", "repair", "check"]
    );
    assert_eq!(states(&events), ["supported", "supported"]);
}

#[tokio::test]
async fn what_stays_unsupported_after_the_repair_is_marked() {
    let world = AcpcWorld::new();
    let mut agent = lead_with_an_unsupported_statement(
        &world,
        vec![
            publish(&two_paragraphs("It is nearly 400 metres tall [p1].")),
            finish(),
        ],
    );
    answer_check(
        &mut agent,
        &second_check("It is nearly 400 metres tall"),
        says(&format!("1 no {REASON}")),
    );

    let (completed, events) = finished(&world, &agent).await;

    for text in [
        "It is nearly 400 metres tall [1!].\n\nIt was finished in 1889 [1].",
        "\n\n*! not supported by its source*\n",
    ] {
        assert!(completed.stdout.contains(text), "{}", completed.stdout);
    }
    assert!(!completed.stdout.contains("No citation was checked"));
    assert_eq!(
        citations(&events)[0],
        json!({"source":1,"passage":"p1","state":"not_supported","reason":REASON})
    );
}

#[tokio::test]
async fn a_lead_that_repairs_nothing_keeps_its_report_with_the_marks() -> anyhow::Result<()> {
    let refused_repair = vec![
        publish_in_vain(&two_paragraphs("It is 330 metres tall [p7].")),
        Step::Exit { code: 9 },
    ];
    for repair in [says("Everything is correct."), refused_repair] {
        let world = AcpcWorld::new();
        let agent = lead_with_an_unsupported_statement(&world, repair);

        let (completed, events) = finished(&world, &agent).await;

        assert!(
            completed
                .stdout
                .contains("It is 400 metres tall [1!].\n\nIt was finished in 1889 [1]."),
            "{}",
            completed.stdout
        );
        assert_eq!(check_tasks(&world, "lead"), [first_check()]);
        assert_eq!(steps(&events), ["research", "write", "check", "repair"]);
    }
    Ok(())
}

#[tokio::test]
async fn a_report_given_as_an_answer_is_refused_checked_and_repaired_too() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut first = saved_facts();
    first.extend(says("It is 400 metres tall [p7]."));
    let refused = script(
        [
            vec![Step::ExpectPromptContains {
                text: "- [p7] is not a saved passage".into(),
            }],
            says(&two_paragraphs(WRONG)),
        ]
        .concat(),
    );
    research_lead(
        &mut agent,
        vec![
            script(first),
            refused,
            repairs_with(says(&two_paragraphs(RIGHT))),
        ],
    );
    answer_check(
        &mut agent,
        &first_check(),
        says(&format!("1 no {REASON}\n2 yes")),
    );
    answer_check(
        &mut agent,
        &second_check("It is 330 metres tall"),
        says("1 yes"),
    );

    let (completed, events) = finished(&world, &agent).await;

    assert!(
        completed.stdout.starts_with(&format!(
            "# {QUESTION}\n\nIt is 330 metres tall [1].\n\nIt was finished in 1889 [1].\n"
        )),
        "{}",
        completed.stdout
    );
    assert_eq!(states(&events), ["supported", "supported"]);
}

#[tokio::test]
async fn a_statement_without_a_clear_answer_is_not_checked() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let body = [
        "One is tall [p1].",
        "Two is tall [p1].",
        "Three is tall [p1].",
        "Four is tall [p1].",
        "Five is tall [p1].",
        "Six is tall [p1].",
    ]
    .join("\n\n");
    let mut lead = saved_facts();
    lead.extend([publish(&body), finish()]);
    research_lead(&mut agent, vec![script(lead)]);
    checker(
        &mut agent,
        "Here are my answers:\n1 yes\n2 yes, but the unit differs\n3 yes\n3 no it is another tower\n5 maybe\n**6**: YES\n7 yes",
    );

    let (completed, events) = finished(&world, &agent).await;

    assert_eq!(
        states(&events),
        [
            "supported",
            "not_checked",
            "not_checked",
            "not_checked",
            "not_checked",
            "supported"
        ]
    );
    for text in [
        "One is tall [1].\n\nTwo is tall [1?].",
        "Six is tall [1].\n",
        "\n\n*? not checked against its source*\n",
    ] {
        assert!(completed.stdout.contains(text), "{}", completed.stdout);
    }
}

#[tokio::test]
async fn nothing_is_shown_as_checked_when_the_checker_fails() {
    let failures = [
        vec![Step::Exit { code: 9 }],
        vec![text("1 yes\n2 yes"), Step::Exit { code: 9 }],
        vec![finish()],
        says(&answer_cut_into("1", "1 yes\n")),
    ];
    for failure in failures {
        let world = AcpcWorld::new();
        let mut agent = harness(&world, "lead");
        let mut lead = saved_facts();
        lead.extend([publish(&two_paragraphs(RIGHT)), finish()]);
        research_lead(&mut agent, vec![script(lead)]);
        agent.prompts = vec![script(failure)];

        let (completed, events) = finished(&world, &agent).await;

        assert!(
            completed.stdout.contains(
                "*No citation was checked.*\n\nIt is 330 metres tall [1].\n\nIt was finished in 1889 [1]."
            ),
            "{}",
            completed.stdout
        );
        assert_eq!(states(&events), ["not_checked", "not_checked"]);
        assert!(parts(&events, "report")[0].get("checked_by").is_none());
        assert_eq!(steps(&events), ["research", "write", "check"]);
    }
}

#[tokio::test]
async fn the_last_lines_of_a_checker_that_thinks_aloud_count() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut lead = saved_facts();
    lead.extend([publish(&two_paragraphs(RIGHT)), finish()]);
    research_lead(&mut agent, vec![script(lead)]);
    let thoughts = "thinking ".repeat(1_000);
    agent.prompts = vec![script(says(&format!("{thoughts}\n1 yes\n2 yes")))];

    let (_, events) = finished(&world, &agent).await;

    assert_eq!(states(&events), ["supported", "supported"]);
}

#[tokio::test]
async fn a_passage_that_no_tool_showed_is_never_shown_as_checked() {
    let unseen = "https://example.com/unseen";
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut lead = saved_facts();
    lead.extend([
        save(unseen, "The tower is painted brown."),
        publish("It is 330 metres tall [p1][p3].\n\nIt is brown [p3]."),
        finish(),
    ]);
    research_lead(&mut agent, vec![script(lead)]);
    let task = second_check("It is 330 metres tall");
    answer_check(
        &mut agent,
        &task,
        [
            vec![page_opened("own", unseen, "The tower is painted brown.")],
            says("1 yes\n2 yes"),
        ]
        .concat(),
    );

    let (completed, events) = finished(&world, &agent).await;

    assert!(
        completed
            .stdout
            .contains("It is 330 metres tall [1][2?].\n\nIt is brown [2?]."),
        "{}",
        completed.stdout
    );
    assert_eq!(check_tasks(&world, "lead"), [task]);
    assert_eq!(states(&events), ["supported", "not_checked", "not_checked"]);
    assert_eq!(parts(&events, "end")[0]["pages"], 1);
}

#[tokio::test]
async fn a_statement_is_checked_with_what_stands_around_it() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let body = "## Size\n\nThe tower has a flag. With it, \u{201c}The tower is 330 metres. Tall.\u{201d} fits [p1], [p2]; it is **old** [p2]. It is grey.\n\nAccording to the city \\[p1\\], the tower is 400 metres tall. It is brown.\n\n| Name | Height | Built |\n|---|---|---|\n| Tower | 330 m [p1] | 1889 [p2] |\n\n- [p1] comes first";
    let mut lead = saved_facts();
    lead.extend([
        publish_in_vain(body),
        publish(&body.replace("metres. Tall.", "metres tall.")),
        finish(),
    ]);
    research_lead(&mut agent, vec![script(lead)]);
    let sentence = "With it, \u{201c}The tower is 330 metres tall.\u{201d} fits";
    let task = check_task(
        &[("p1", FACT), ("p2", BUILT_FACT)],
        &[
            (
                "Size\nThe tower has a flag.",
                sentence,
                "it is old",
                &["p1", "p2"],
            ),
            (
                &format!("Size\nThe tower has a flag. {sentence}"),
                "it is old",
                "",
                &["p2"],
            ),
            (
                "Size",
                "According to the city",
                "the tower is 400 metres tall.",
                &["p1"],
            ),
            (
                "Size\nName | Height | Built |",
                "Tower | 330 m",
                "1889",
                &["p1"],
            ),
            (
                "Size\nName | Height | Built |\nTower | 330 m",
                "1889",
                "",
                &["p2"],
            ),
        ],
    );
    answer_check(&mut agent, &task, says("1 yes\n2 yes\n4 yes\n5 yes"));

    let (completed, _) = finished(&world, &agent).await;

    for text in [
        "fits [1], [1]; it is **old** [1].",
        "According to the city [1?], the tower",
        "| Tower | 330 m [1] | 1889 [1] |",
        "- [1?] comes first",
    ] {
        assert!(completed.stdout.contains(text), "{}", completed.stdout);
    }
}

#[tokio::test]
async fn a_report_with_sixty_long_passages_is_checked_completely() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let facts: Vec<String> = (1..=60)
        .map(|number| format!("Fact {number}: {}", "word ".repeat(220)))
        .collect();
    let mut lead = vec![page_opened("open", PAGE, &facts.join("\n"))];
    lead.extend(facts.iter().map(|fact| save(PAGE, fact)));
    let body: Vec<_> = (1..=60)
        .map(|number| format!("Part {number} of the tower has a fact of its own [p{number}]."))
        .collect();
    lead.extend([publish(&body.join(" ")), finish()]);
    research_lead(&mut agent, vec![script(lead)]);
    let yes: Vec<_> = (1..=30).map(|number| format!("{number} yes")).collect();
    checker(&mut agent, &yes.join("\n"));

    let (_, events) = finished(&world, &agent).await;

    assert_eq!(states(&events), vec![json!("supported"); 60]);
}

#[tokio::test]
async fn answers_that_came_before_the_time_limit_count() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let texts: Vec<String> = (1..=15)
        .map(|number| format!("Part {number} is tall"))
        .collect();
    let body: Vec<_> = texts.iter().map(|text| format!("{text} [p1].")).collect();
    let mut lead = saved_facts();
    lead.extend([publish(&body.join("\n\n")), finish()]);
    research_lead(&mut agent, vec![script(lead)]);
    let task = |texts: &[String]| {
        let statements: Vec<CheckedStatement<'_>> = texts
            .iter()
            .map(|text| ("", text.as_str(), "", ["p1"].as_slice()))
            .collect();
        check_task(&[("p1", FACT)], &statements)
    };
    let answers: Vec<_> = (1..=10).map(|number| format!("{number} yes")).collect();
    answer_check(&mut agent, &task(&texts[..10]), says(&answers.join("\n")));
    answer_check(
        &mut agent,
        &task(&texts[10..]),
        vec![text("1 yes\n"), Step::WaitCancel, finish()],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed =
        research_with_times(&world, &["--allow-web"], &[("ACPC_RESEARCH_END_SECS", "3")]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    let events = events(&world, &completed).await;
    assert_eq!(parts(&events, "end")[0]["reason"], "time_limit");
    let states = states(&events);
    assert!(states[..10].iter().all(|state| state == "supported"));
    assert!(states[10..].iter().all(|state| state == "not_checked"));
    assert!(
        completed
            .stdout
            .contains("Part 10 is tall [1].\n\nPart 11 is tall [1?].")
    );
}

async fn checked_by(
    candidates: Vec<TierCandidate>,
    lead_model: Option<&str>,
) -> anyhow::Result<Value> {
    let world = AcpcWorld::new();
    for name in ["lead", "other", "third"] {
        let mut scenario = harness(&world, name);
        scenario.controls.models = ["small", "large"].map(model).to_vec();
        scenario.controls.current_model = lead_model.unwrap_or("small").into();
        let mut lead = saved_facts();
        lead.extend([publish(RIGHT), finish()]);
        research_lead(&mut scenario, vec![script(lead)]);
        checker(&mut scenario, "1 yes");
        world.seed_fake_harness_as(name, &scenario, name == "lead");
    }
    save_candidates(&world, Vec::new(), candidates).await?;
    let mut command = research_alone_command(&world, COMMAND, &["--allow-web"]);
    let completed = Box::pin(run_capture(&mut command, 30)).await;
    assert!(completed.success(), "{}", completed.stderr);
    let events = events(&world, &completed).await;
    Ok(parts(&events, "report")[0]["checked_by"].clone())
}

#[tokio::test]
async fn another_harness_checks_before_another_model_and_the_smartest_of_these()
-> anyhow::Result<()> {
    let same = || candidate("lead", Some("small"), 10);
    let larger = || candidate("lead", Some("large"), 1);
    assert_eq!(
        Box::pin(checked_by(
            vec![
                same(),
                candidate("other", None, 4),
                candidate("third", Some("large"), 8),
                larger(),
            ],
            None
        ))
        .await?,
        json!({"harness":"third","model":"large"})
    );
    assert_eq!(
        Box::pin(checked_by(vec![same(), larger()], None)).await?,
        json!({"harness":"lead","model":"large"})
    );
    assert_eq!(
        Box::pin(checked_by(vec![same()], None)).await?,
        json!({"harness":"lead","model":"small"})
    );
    Ok(())
}
