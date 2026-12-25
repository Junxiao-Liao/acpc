use acpc_e2e::db_fixtures::connect;

use crate::candidates::support::{refused_delegate, started, started_assignments};
use acpc_e2e::orchestration_support::research::*;

#[tokio::test]
async fn a_single_harness_researches_with_its_own_workers_and_writes_the_report()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        reporting_lead("It is 330 metres tall [p1].\n\nNobody cited this."),
    );
    researcher(&mut agent, WORKER_QUESTION, finding_researcher());
    checker(&mut agent, "1 yes");
    world.seed_fake_harness_as("lead", &agent, true);
    connect(&world.data_dir)
        .await?
        .execute("UPDATE harnesses SET consumer_subscription = 1", ())
        .await?;

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    let (log, _, _) = role_paths(&world, "lead");
    assert_logs_clean(&[log]);
    let report = format!(
        "# Height of the tower\n\nIt is 330 metres tall [1].\n\nNobody cited this.\n\n## Sources\n\n1. [The tower]({PAGE})"
    );
    assert_eq!(completed.stdout, format!("{report}\n"));
    for line in [
        "Warning: downstream harness(es) [lead] are marked consumer_subscription",
        "○ How is it measured?",
        "✓ How is it measured?",
        "The tower · https://example.com/tower",
        "citation-check-1",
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
    assert_eq!(steps(&events), ["research", "write", "check"]);
    let published = parts(&events, "report");
    assert_eq!(published.len(), 1);
    assert_eq!(
        published[0]["citations"],
        json!([{"source":1,"passage":"p1","state":"supported"}])
    );
    assert_eq!(published[0]["checked_by"], json!({"harness":"lead"}));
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
    Ok(())
}

#[tokio::test]
async fn a_session_with_tiers_researches_with_its_worker_candidates_only() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let second_protocol = |name: &str| {
        let mut scenario =
            orchestration_capability_scenario(&world, name, FakeVersion::V2, true, true, false).0;
        checker(&mut scenario, "1 yes");
        scenario
    };
    let mut lead = second_protocol("lead");
    let mut scripts = reporting_lead("It is 330 metres tall [p1].");
    scripts[0].steps = vec![
        refused_delegate(json!({"task":WORKER_QUESTION}), "refused"),
        call(
            "delegate",
            json!({"task":WORKER_QUESTION,"candidate":"other"}),
            "delegate",
        ),
        finish(),
    ];
    research_lead(&mut lead, scripts);
    world.seed_fake_harness_as("lead", &lead, true);
    let mut other = second_protocol("other");
    researcher(&mut other, WORKER_QUESTION, finding_researcher());
    world.seed_fake_harness_as("other", &other, false);
    for unused in ["middle", "worker"] {
        world.seed_fake_harness_as(unused, &harness(&world, unused), false);
    }

    let completed = research(
        &world,
        &[
            "--allow-web",
            "--middle",
            "middle",
            "--worker-candidate",
            "harness=worker,intelligence=3",
            "--worker-candidate",
            "harness=other,intelligence=9",
            "--allow-automated-workers",
        ],
    )
    .await;

    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stdout.contains("It is 330 metres tall [1]."));
    assert_logs_clean(&["lead", "other"].map(|role| role_paths(&world, role).0));
    for unused in ["middle", "worker"] {
        assert!(!role_paths(&world, unused).2.exists(), "{unused} was used");
    }
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("citation-check-1", "other", None, 1),
            started("research", "lead", None, 1),
            started("worker-1", "other", None, 1),
        ]
    );
    let refused = answers(&records(&world, "lead"), "refused");
    let refused = refused[0].as_str().expect("refusal");
    assert!(refused.contains("- worker (intelligence 3)"), "{refused}");
    let events = events(&world, &completed).await;
    assert_eq!(parts(&events, "passage")[0]["origin"], "tool_output");
    Ok(())
}
