use std::collections::BTreeMap;

use super::support::*;
use acpc_e2e::fake_acp_spec::{FakeVersion, McpCallStep};
use acpc_e2e::orchestration_support::orchestration_scenario;

const TASKS: [&str; 2] = ["first task", "second task"];
const WORDS: usize = 300;
const PREVIEWS: usize = 100;

fn delegate(task: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks":[{"label": task.replace(' ', "-"), "task": task}]}),
        ..McpCallStep::default()
    })
}

fn preview(index: usize) -> Step {
    let shown = format!("line {index} of the output");
    Step::Update {
        update: json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "long-command",
            "status": "in_progress",
            "content": [{"type": "content", "content": {"type": "text", "text": shown}}],
        }),
    }
}

fn worker_steps(task: &str) -> Vec<Step> {
    let words = (0..WORDS).map(|index| format!("{task} {index}. "));
    let mut steps = vec![
        Step::Chunks {
            pieces: words.collect(),
            message_id: None,
        },
        Step::Update {
            update: json!({"sessionUpdate": "tool_call", "toolCallId": "long-command", "title": "long command", "kind": "execute", "status": "pending"}),
        },
    ];
    steps.extend((0..PREVIEWS).map(preview));
    steps.push(Step::Update {
        update: json!({"sessionUpdate": "tool_call_update", "toolCallId": "long-command", "status": "completed"}),
    });
    steps.extend([text("done"), finish()]);
    steps
}

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn updates_of<'a>(rows: &'a [Value], worker: &str, kind: &str) -> Vec<&'a Value> {
    rows.iter()
        .filter(|row| row["session_id"] == worker && row["update"]["sessionUpdate"] == kind)
        .map(|row| &row["update"])
        .collect()
}

#[tokio::test]
async fn streams_of_two_workers_are_stored_in_few_rows_and_completely() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, ..) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![script(
        TASKS.into_iter().map(delegate).chain([finish()]).collect(),
    )];
    lead.prompts
        .extend((0..2).map(|_| script(vec![text("All done."), finish()])));
    let (mut worker, ..) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = TASKS
        .map(|task| (task.to_owned(), vec![script(worker_steps(task))]))
        .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let options = ["--worker", "worker", "--allow-automated-workers"];
    let completed = world.prompt_extra("lead", "start", &options).await;
    assert!(completed.success(), "{completed:?}");
    let session = completed.session_id().expect("session id");
    let rows = world.replay_events(&session, None).await;
    let expected: Vec<i64> = (1..).take(rows.len()).collect();
    let numbers: Vec<_> = rows.iter().filter_map(|row| row["seq"].as_i64()).collect();
    assert_eq!(numbers, expected, "the sequence has gaps");
    for task in TASKS {
        let worker = task.replace(' ', "-");
        let chunks = updates_of(&rows, &worker, "agent_message_chunk");
        let said: String = chunks
            .iter()
            .filter_map(|update| update["content"]["text"].as_str())
            .collect();
        let whole: String = (0..WORDS)
            .map(|index| format!("{task} {index}. "))
            .collect();
        assert_eq!(said, whole + "done");
        let previews = updates_of(&rows, &worker, "tool_call_update");
        assert!(
            chunks.len() + previews.len() < (WORDS + PREVIEWS) / 10,
            "{} chunks and {} previews of {worker} were stored",
            chunks.len(),
            previews.len()
        );
        let shown = previews
            .iter()
            .flat_map(|update| update.as_object().into_iter().flatten())
            .collect::<BTreeMap<_, _>>();
        assert_eq!(shown[&"status".to_owned()], "completed");
        assert_eq!(
            shown[&"content".to_owned()][0]["content"]["text"],
            format!("line {} of the output", PREVIEWS - 1),
            "the last preview is lost: {previews:?}"
        );
    }
    world.assert_clean_fixture();
    Ok(())
}
