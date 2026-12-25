use super::support::*;

#[tokio::test]
async fn a_single_harness_researches_with_its_own_workers_and_writes_the_report() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        reporting_lead("It is 330 metres tall [p1].\n\nNobody cited this."),
    );
    researcher(&mut agent, WORKER_QUESTION, finding_researcher());
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    let (log, _, _) = role_paths(&world, "lead");
    assert_logs_clean(&[log]);
    let report = format!(
        "# Height of the tower\n\n*No citation was checked.*\n\nIt is 330 metres tall [1].\n\nNobody cited this.\n\n## Sources\n\n1. [The tower]({PAGE})"
    );
    assert_eq!(completed.stdout, format!("{report}\n"));
    for line in [
        "○ How is it measured?",
        "✓ How is it measured?",
        "The tower · https://example.com/tower",
        "1 source · 0:0",
    ] {
        assert!(
            completed.stderr.contains(line),
            "{line}: {}",
            completed.stderr
        );
    }

    let events = events(&world, &completed).await;
    let submitted: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .collect();
    assert_eq!(submitted.len(), 1);
    assert_eq!(submitted[0]["text"], QUESTION);
    assert_eq!(submitted[0]["research"], json!({"depth":"standard"}));
    let turn_id = &submitted[0]["turn_id"];
    let plans = parts(&events, "plan");
    assert_eq!(plans.len(), 2);
    assert!(plans.iter().all(|plan| plan["turn_id"] == *turn_id));
    let passages = parts(&events, "passage");
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0]["id"], "p1");
    assert_eq!(passages[0]["excerpt"], FACT);
    assert_eq!(passages[0]["origin"], "tool_output");
    let activity = parts(&events, "activity");
    assert_eq!(activity.len(), 1);
    assert_eq!(activity[0]["kind"], "page");
    assert_eq!(activity[0]["text"], PAGE);
    let steps: Vec<_> = parts(&events, "step")
        .into_iter()
        .map(|step| step["step"].clone())
        .collect();
    assert_eq!(steps, ["research", "write"]);
    let published = parts(&events, "report");
    assert_eq!(published.len(), 1);
    assert_eq!(
        published[0]["citations"],
        json!([{"source":1,"passage":"p1","state":"not_checked"}])
    );
    assert_eq!(published[0]["uncited_paragraphs"], 1);
    let answer = events
        .iter()
        .find(|event| event["kind"] == "agent_update")
        .expect("report message");
    assert_eq!(answer["update"]["messageId"], published[0]["message_id"]);
    assert_eq!(answer["update"]["content"]["text"], report);
    let ends = parts(&events, "end");
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0]["reason"], "completed");
    assert_eq!(
        (&ends[0]["pages"], &ends[0]["passages"]),
        (&json!(1), &json!(1))
    );
    let last = events.last().expect("events");
    assert_eq!(last["kind"], "prompt_finished");
    assert_eq!(last["turn_id"], *turn_id);
}
