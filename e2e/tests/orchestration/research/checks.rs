use acpc_e2e::orchestration_support::validation::{assert_rpc_validation, validation_request};

use super::support::*;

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
            &json!({"query":"tower"}),
            &format!("1. [Another tower]({other})."),
        ),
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
            (json!("p2"), json!("tool_url")),
            (json!("p3"), json!("unseen")),
            (json!("p3"), json!("tool_output")),
        ]
    );
    let note = prompt_file("research/open_page_first.md");
    assert_eq!(saved[2]["note"], note.trim());
    assert!(saved[3].get("note").is_none());
    let events = events(&world, &completed).await;
    let activity: Vec<_> = parts(&events, "activity")
        .into_iter()
        .map(|activity| (activity["kind"].clone(), activity["text"].clone()))
        .collect();
    assert_eq!(
        activity,
        [
            (json!("page"), json!(format!("{PAGE}#history"))),
            (json!("search"), json!("tower")),
            (json!("page"), json!(unseen)),
        ]
    );
    let end = parts(&events, "end")[0];
    assert_eq!((&end["searches"], &end["pages"]), (&json!(1), &json!(2)));
}

#[tokio::test]
async fn numbers_belong_to_sources_and_only_real_passages_are_cited() {
    let second = "https://example.com/paris_(city)";
    let body = [
        "# Height of the tower",
        "",
        "It is tall [p1](see above), very [P2; p3] tall [p9].",
        "",
        "| Name | Height |",
        "|---|---|",
        "| Tower | 330 [p3] |",
        "",
        "The list says [3] and `[p1]`, escaped \\[p1\\].",
        "",
        "```",
        "[p1]",
        "```",
    ]
    .join("\n");
    let (world, completed) = lead_alone(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        save(&format!("{PAGE}#top"), "Another fact."),
        call(
            "save_passage",
            json!({"url":second,"title":"Paris\u{7} [city]","excerpt":"Paris"}),
            "saved",
        ),
        publish(&body),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    let report = [
        "# Height of the tower",
        "",
        "*No citation was checked.*",
        "",
        "It is tall [1] (see above), very [1][2] tall.",
        "",
        "| Name | Height |",
        "|---|---|",
        "| Tower | 330 [2] |",
        "",
        "The list says \\[3\\] and `[p1]`, escaped \\[p1\\].",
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
    ]
    .join("\n");
    assert_eq!(completed.stdout, report);
    let events = events(&world, &completed).await;
    let cited: Vec<_> = parts(&events, "report")[0]["citations"]
        .as_array()
        .expect("citations")
        .iter()
        .map(|citation| (citation["source"].clone(), citation["passage"].clone()))
        .collect();
    assert_eq!(
        cited,
        [
            (json!(1), json!("p1")),
            (json!(1), json!("p2")),
            (json!(2), json!("p3")),
            (json!(2), json!("p3")),
        ]
    );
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
        text("It is 330 metres tall [p1]."),
        finish(),
    ])
    .await;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(
        completed.stdout.starts_with(&format!(
            "# {QUESTION}\n\n*No citation was checked.*\n\nIt is 330 metres tall [1].\n"
        )),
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
