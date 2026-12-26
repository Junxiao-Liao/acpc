use acpc_e2e::orchestration_support::validation::{assert_rpc_validation, validation_request};

use acpc_e2e::orchestration_support::research::*;

async fn lead_alone(steps: Vec<Step>) -> (AcpcWorld, Completed) {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness_as("lead", &agent, true);
    let completed = research(&world, &["--allow-web"]).await;
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    (world, completed)
}

#[tokio::test]
async fn a_passage_is_traced_to_what_the_tools_of_the_harness_showed() {
    let other = "https://example.com/tower_(other)";
    let unseen = "https://example.com/unseen";
    let own_tool = |id: &str, excerpt: &str| Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":"mcp__acpc-subagents__save_passage",
            "kind":"other",
            "status":"completed",
            "rawInput":passage(unseen, excerpt),
            "content":[{"type":"content","content":{"type":"text","text":excerpt}}],
        }),
    };
    let (world, completed) = lead_alone(vec![
        page_opened(
            "open",
            &format!("{PAGE}#history"),
            "The  TOWER is “330 metres”\n tall.",
        ),
        save(PAGE, "the tower is \"330 metres\" tall."),
        tool_event(
            "search",
            "search",
            &json!({"query":format!("tower {other}")}),
            &format!("1. [Another tower]({other})."),
        ),
        save(other, "A sentence that no tool showed."),
        Step::Update {
            update: json!({
                "sessionUpdate":"tool_call",
                "toolCallId":"hidden",
                "title":format!("Fetched {other}"),
                "kind":"fetch",
                "status":"completed",
                "content":[{"type":"content","content":{"type":"text","text":"332 lines"}}],
            }),
        },
        save(other, "A sentence that no tool showed."),
        own_tool("own", "Remembered from training."),
        Step::Update {
            update: json!({
                "sessionUpdate":"tool_call_update",
                "toolCallId":"own",
                "status":"completed",
                "rawOutput":{"saved":"Remembered from training."},
            }),
        },
        save(unseen, "Remembered from training."),
        page_opened("late", unseen, "Remembered from training."),
        save(unseen, "Remembered from training."),
        tool_event("notes", "read", &json!({"path":"notes.md"}), "nothing"),
        publish("Three facts [p1, p2][p3]."),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    let saved = answers(&records(&world, "lead"), "saved");
    let origins: Vec<_> = saved
        .iter()
        .map(|answer| (answer["id"].clone(), answer["origin"].clone()))
        .collect();
    assert_eq!(
        origins,
        [
            (json!("p1"), json!("tool_output")),
            (json!("p2"), json!("unseen")),
            (json!("p2"), json!("tool_url")),
            (json!("p3"), json!("unseen")),
            (json!("p3"), json!("tool_output")),
        ]
    );
    let note = prompt_file("research/open_page_first.md");
    let noted: Vec<_> = saved
        .iter()
        .map(|answer| answer.get("note").is_some())
        .collect();
    assert_eq!(noted, [false, true, false, true, false]);
    assert_eq!(saved[1]["note"], note.trim());
    let events = events(&world, &completed).await;
    let activity: Vec<_> = parts(&events, "activity")
        .into_iter()
        .map(|activity| (activity["kind"].clone(), activity["text"].clone()))
        .collect();
    assert_eq!(
        activity,
        [
            (json!("page"), json!(format!("{PAGE}#history"))),
            (json!("search"), json!(format!("tower {other}"))),
            (json!("page"), json!(other)),
            (json!("page"), json!(unseen)),
        ]
    );
    let end = parts(&events, "end")[0];
    assert_eq!((&end["searches"], &end["pages"]), (&json!(1), &json!(3)));
}

#[tokio::test]
async fn a_page_that_nobody_opened_stays_unseen() {
    let address = |name: &str| format!("https://example.com/{name}");
    let words = |name: &str| format!("Words about {name}.");
    let other_page = page_opened("open", PAGE, &words("another-page"));
    let file = tool_event("read", "read", &json!({"path":"notes"}), &words("file"));
    let to_do = json!({"items":[{"text":format!("Open {}", address("to-do"))}]});
    let to_do = tool_event("list", "think", &to_do, "saved");
    let compared = format!("Compare it with {}", address("compared"));
    let compared = json!({"url":PAGE,"prompt":compared});
    let compared = tool_event("compare", "fetch", &compared, "done");
    let arguments = passage(&address("saving"), &words("saving"));
    let saving = json!({"tool":"save_passage","arguments":arguments});
    let saving = tool_event("save", "other", &saving, "saved");
    let listed = format!("{}\n{}", address("listed"), words("listed"));
    let listed = tool_event("search", "search", &json!({"query":"words"}), &listed);
    let asked = json!({"prompt":format!("Read {}, please", address("asked"))});
    let asked = tool_event("ask", "fetch", &asked, "done");
    let cases = [
        ("another-page", other_page, "unseen"),
        ("file", file, "unseen"),
        ("to-do", to_do, "unseen"),
        ("compared", compared, "unseen"),
        ("saving", saving, "unseen"),
        ("listed", listed, "tool_output"),
        ("asked", asked, "tool_url"),
    ];
    let expected = cases.clone().map(|(_, _, origin)| json!(origin));
    let mut steps: Vec<Step> = cases
        .into_iter()
        .flat_map(|(name, event, _)| [event, save(&address(name), &words(name))])
        .collect();
    steps.extend([publish("These are words [p1]."), finish()]);

    let (world, completed) = lead_alone(steps).await;

    assert!(completed.success(), "{}", completed.stderr);
    let origins: Vec<_> = answers(&records(&world, "lead"), "saved")
        .iter()
        .map(|answer| answer["origin"].clone())
        .collect();
    assert_eq!(origins, expected);
    assert!(completed.stdout.contains("*No citation was checked.*"));
}

const SECOND_PAGE: &str = "https://example.com/paris_(city)";

fn draft_with_problems() -> String {
    [
        "# Height of the tower",
        "",
        "It is tall [p1](see above), very [P2; p3] tall [p9]. See [the site](https://example.com/more) and [p1-p3].",
        "",
        "He said that \u{201c}the tower is four hundred metres\u{201d} tall [p1].",
        "Others say \u{201e}The tower \u{2026} metres tall\u{201c}, \"not quoted words\" and \u{ab} the TOWER is \u{bb} [p1].",
        "",
        "| Name | Height |",
        "|---|---|",
        "| Tower | 330 [p3] |",
        "",
        "The list says [3], \\[3?\\] and `[p1]`, escaped \\[p1\\], https://example.com/bare.",
        "",
        "```",
        "[p1]",
        "```",
        "",
        "[note]: https://example.com/note",
        "[p2]: https://example.com/definition",
    ]
    .join("\n")
}

fn marked_draft_with_problems() -> String {
    [
        "# Height of the tower",
        "",
        "It is tall [1?] (see above), very [1?][2?] tall. See the site and (p1-p3).",
        "",
        "He said that \u{201c}the tower is four hundred metres\u{201d} tall [1!].",
        "Others say \u{201e}The tower \u{2026} metres tall\u{201c}, \"not quoted words\" and \u{ab} the TOWER is \u{bb} [1?].",
        "",
        "| Name | Height |",
        "|---|---|",
        "| Tower | 330 [2?] |",
        "",
        "The list says (3), (3?) and `[p1]`, escaped [1?], https://example.com/bare.",
        "",
        "```",
        "[p1]",
        "```",
        "",
        "## Sources",
        "",
        "1. [The tower](https://example.com/tower)",
        "2. [Paris \\[city\\]](<https://example.com/paris_(city)>)",
        "",
        "*? not checked against its source \u{b7} ! not supported by its source*",
        "",
    ]
    .join("\n")
}

#[tokio::test]
async fn a_draft_with_problems_is_refused_three_times_and_then_marked() {
    let body = draft_with_problems();
    let (world, completed) = lead_alone(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        save(&format!("{PAGE}#top"), "Another fact."),
        call(
            "save_passage",
            json!({"url":SECOND_PAGE,"title":"Paris\u{7} [city]","excerpt":"Paris"}),
            "saved",
        ),
        publish_in_vain("It is 330 metres tall."),
        publish_in_vain(&body),
        publish_in_vain(&body),
        publish(&body),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    let refusal = |problems: &[&str]| {
        let problems = problems.iter().map(|problem| format!("- {problem}"));
        prompt_file("research/report_refused.md")
            .replace("{{problems}}", &problems.collect::<Vec<_>>().join("\n"))
    };
    let refused = answers(&records(&world, "lead"), "refused");
    assert_eq!(refused[0], refusal(&["no statement cites a passage"]));
    assert_eq!(
        refused[1],
        refusal(&[
            "[p9] is not a saved passage (after \"tall\")",
            "[p1-p3] is not a passage id",
            "[3] is not a passage id",
            "\\[3?\\] is not a passage id",
            "no passage cited there has the quoted words \"the tower is four hundred metres\"",
            "remove the link \"[the site](https://example.com/more)\"",
            "remove the link \"[note]: https://example.com/note\"",
            "remove the link \"[p2]: https://example.com/definition\"",
            "remove the link \"https://example.com/bare\"",
        ])
    );
    assert_eq!(completed.stdout, marked_draft_with_problems());
    let events = events(&world, &completed).await;
    assert_eq!(parts(&events, "report")[0]["uncited_paragraphs"], 0);
    let cited: Vec<_> = citations(&events)
        .into_iter()
        .map(|citation| {
            (
                citation["source"].clone(),
                citation["passage"].clone(),
                citation["state"].clone(),
            )
        })
        .collect();
    let citation =
        |source: usize, passage: &str, state: &str| (json!(source), json!(passage), json!(state));
    assert_eq!(
        cited,
        [
            citation(1, "p1", "not_checked"),
            citation(1, "p2", "not_checked"),
            citation(2, "p3", "not_checked"),
            citation(1, "p1", "not_supported"),
            citation(1, "p1", "not_checked"),
            citation(2, "p3", "not_checked"),
            citation(1, "p1", "not_checked"),
        ]
    );
    assert_eq!(
        citations(&events)[3]["reason"],
        "The quoted words are not in the saved passage."
    );
}

#[tokio::test]
async fn a_report_keeps_no_more_citations_than_it_may_have() {
    let body = format!("It is 330 metres tall {}.", "[p1]".repeat(1_200));
    let (world, completed) = lead_alone(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        publish_in_vain(&body),
        publish_in_vain(&body),
        publish_in_vain(&body),
        publish(&body),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    let problem = "- 1200 citations; a report has at most 1000";
    let refusal = prompt_file("research/report_refused.md").replace("{{problems}}", problem);
    let refused = answers(&records(&world, "lead"), "refused");
    assert_eq!(refused, [refusal.as_str(); 3]);
    assert_eq!(citations(&events(&world, &completed).await).len(), 1_000);
    let kept = format!("It is 330 metres tall {}.\n", "[1]".repeat(1_000));
    assert!(completed.stdout.contains(&kept), "{}", completed.stdout);
}

#[tokio::test]
async fn a_lead_that_gives_up_after_a_refusal_is_asked_again() {
    let body = "It is 330 metres tall [p2].";
    let asked_again = || {
        script(vec![
            Step::ExpectPromptContains {
                text: "- [p2] is not a saved passage (after \"It is 330 metres tall\")".into(),
            },
            text("I cannot publish it."),
            finish(),
        ])
    };
    let drafts = [
        (
            vec![publish_in_vain(body), text("I cannot publish it.")],
            vec![asked_again(), asked_again()],
        ),
        (
            vec![text(format!("# Height of the tower\n\n{body}"))],
            vec![asked_again(), asked_again(), asked_again()],
        ),
    ];
    for (draft, later_answers) in drafts {
        let world = AcpcWorld::new();
        let mut agent = harness(&world, "lead");
        let mut first = vec![page_opened("open", PAGE, FACT), save(PAGE, FACT)];
        first.extend(draft);
        first.push(finish());
        let mut scripts = vec![script(first)];
        scripts.extend(later_answers);
        research_lead(&mut agent, scripts);
        world.seed_fake_harness_as("lead", &agent, true);

        let completed = research(&world, &["--allow-web"]).await;

        assert!(completed.success(), "{}", completed.stderr);
        assert_logs_clean(&[role_paths(&world, "lead").0]);
        assert_eq!(
            completed.stdout,
            "# Height of the tower\n\n*This report cites no source.*\n\nIt is 330 metres tall.\n"
        );
    }
}

#[tokio::test]
async fn wrong_arguments_are_refused_with_the_name_of_the_key() {
    let wrong = [
        (
            "save_passage",
            json!({"url":"file:///etc/passwd","title":"x","excerpt":"x"}),
            "'url' must be an http or https address",
        ),
        (
            "save_passage",
            passage(PAGE, &"x".repeat(1201)),
            "'excerpt' must have 1 to 1200 bytes",
        ),
        (
            "save_passage",
            json!({"url":PAGE,"title":"x","excerpt":"x","id":"p7"}),
            "unknown argument(s): id",
        ),
        (
            "set_plan",
            json!({"questions":[{"text":"x","state":"done"}]}),
            "'state' (open, answered or unanswered)",
        ),
        ("publish_report", json!({"title":"x"}), "'body'"),
        (
            "publish_report",
            json!({"title":"x","body":"x","no_web_access":"x"}),
            "or only 'no_web_access'",
        ),
    ];
    let mut steps: Vec<_> = wrong
        .iter()
        .enumerate()
        .map(|(number, (tool, arguments, _))| {
            validation_request(tool, arguments, &format!("wrong-{number}"))
        })
        .collect();
    steps.extend([text("nothing"), finish()]);
    let (world, _) = lead_alone(steps).await;
    let rows = records(&world, "lead");
    for (number, (_, _, named)) in wrong.iter().enumerate() {
        assert_rpc_validation(&rows, &format!("wrong-{number}"), named);
    }
}

#[tokio::test]
async fn an_answer_from_memory_is_not_a_report() {
    let long = format!(
        "# The tower\n\n{}",
        "I remember that it is tall. ".repeat(20)
    );
    for (answer, shown) in [
        (
            "My \u{1b}[31mweb tools are missing.",
            "Error: My [31mweb tools are missing.",
        ),
        (long.as_str(), "Error: No web page was read."),
    ] {
        let (world, completed) = lead_alone(vec![text(answer), finish()]).await;
        assert_eq!(completed.code, Some(1));
        assert!(completed.stdout.is_empty(), "{}", completed.stdout);
        assert!(completed.stderr.contains(shown), "{}", completed.stderr);
        assert!(!completed.stderr.contains("Add --allow-web"));
        let events = events(&world, &completed).await;
        assert_eq!(parts(&events, "end")[0]["reason"], "no_web_access");
    }
}

#[tokio::test]
async fn a_final_answer_becomes_the_report_when_nothing_was_published() {
    let (_, completed) = lead_alone(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        text("# Height [1]\n\nIt is 330 metres tall [p1]."),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(
        completed.stdout.starts_with(
            "# Height (1)\n\n*No citation was checked.*\n\nIt is 330 metres tall [1].\n"
        ),
        "{}",
        completed.stdout
    );
}

#[tokio::test]
async fn only_what_a_finished_tool_call_showed_counts_as_seen() {
    let asked = |id: &str, url: &str| Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":format!("Fetch {url}"),
            "kind":"fetch",
            "status":"pending",
            "rawInput":{"url":url},
            "content":[{"type":"content","content":{"type":"text","text":FACT}}],
        }),
    };
    let ended = |id: &str, status: &str| Step::Update {
        update: json!({
            "sessionUpdate":"tool_call_update",
            "toolCallId":id,
            "status":status,
        }),
    };
    let blocked = "https://example.com/blocked";
    let (world, completed) = lead_alone(vec![
        asked("open", PAGE),
        ended("open", "completed"),
        asked("blocked", blocked),
        ended("blocked", "failed"),
        save(PAGE, FACT),
        save(blocked, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    let origins: Vec<_> = answers(&records(&world, "lead"), "saved")
        .iter()
        .map(|answer| answer["origin"].clone())
        .collect();
    assert_eq!(origins, ["tool_url", "unseen"]);
}
