use std::path::Path;

use acpc_e2e::acpc_world::harness_is_closed;
use acpc_e2e::orchestration_support::research::*;

use crate::recovery::assignment_rows;

pub fn stay_here(world: &AcpcWorld) -> Vec<Step> {
    vec![
        Step::WriteFile {
            path: world.path("reached").display().to_string(),
            content: "reached".into(),
        },
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]
}

pub async fn assert_ledger_is_closed(data_dir: &Path) -> anyhow::Result<()> {
    for row in assignment_rows(data_dir).await? {
        assert_eq!(row["outcome_consumed"], 1, "{row}");
        assert!(row["ended_at_ms"].is_number(), "{row}");
        assert_ne!(row["status"], "running", "{row}");
    }
    Ok(())
}

#[tokio::test]
async fn a_crashed_worker_is_reported_to_the_lead_and_the_run_goes_on() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                save(PAGE, FACT),
                delegate(WORKER_QUESTION),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "\"status\":\"failed\"".into(),
                },
                publish("It is 330 metres tall [p1]."),
                finish(),
            ]),
        ],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![script(vec![Step::Exit { code: 9 }])],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
}

async fn lead_crashes_after(steps: Vec<Step>) -> anyhow::Result<(Completed, Vec<Value>)> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut first = vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        delegate(WORKER_QUESTION),
        Step::WaitFile {
            path: world.path("reached").display().to_string(),
            timeout_ms: Some(10_000),
        },
    ];
    first.extend(steps);
    first.push(Step::Exit { code: 9 });
    research_lead(&mut agent, vec![script(first)]);
    let worker = script(stay_here(&world));
    researcher(&mut agent, WORKER_QUESTION, vec![worker]);
    world.seed_fake_harness_as("lead", &agent, true);
    let completed = research(&world, &["--allow-web"]).await;
    #[cfg(unix)]
    crate::research::control::assert_no_process_left(&world).await;
    assert!(harness_is_closed(&role_paths(&world, "lead").2));
    assert_ledger_is_closed(&world.data_dir).await?;
    let events = events(&world, &completed).await;
    Ok((completed, events))
}

#[tokio::test]
async fn a_crashed_lead_ends_the_run_and_its_workers() -> anyhow::Result<()> {
    let (completed, events) = lead_crashes_after(Vec::new()).await?;
    assert_eq!(completed.code, Some(1));
    assert!(completed.stdout.is_empty(), "{}", completed.stdout);
    let end = parts(&events, "end")[0];
    assert_eq!(end["reason"], "failed");
    let reason = end["message"].as_str().expect("reason");
    assert!(
        completed.stderr.contains(&format!("Error: {reason}")),
        "{}",
        completed.stderr
    );
    assert_eq!(events.last().expect("events")["kind"], "prompt_failed");
    Ok(())
}

#[tokio::test]
async fn a_published_report_survives_a_crash_of_the_lead() -> anyhow::Result<()> {
    let (completed, events) =
        lead_crashes_after(vec![publish("It is 330 metres tall [p1].")]).await?;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stdout.contains("It is 330 metres tall [1]."));
    assert_eq!(parts(&events, "end")[0]["reason"], "completed");
    Ok(())
}
