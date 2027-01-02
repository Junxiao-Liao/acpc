use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures::{connect, scalar_count};
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::interactive::InteractiveRun;
use tokio::time::{sleep, timeout};

fn chunks(pieces: &[String]) -> Step {
    Step::Chunks {
        pieces: pieces.to_vec(),
        message_id: Some("long-answer".into()),
    }
}

async fn wait_for_finished_turn(world: &AcpcWorld) -> anyhow::Result<()> {
    let finished = "SELECT count(*) FROM session_events WHERE kind = 'prompt_finished'";
    timeout(LONGEST_WAIT, async {
        while scalar_count(&world.data_dir, finished).await? == 0 {
            sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    })
    .await?
}

#[tokio::test]
async fn an_answer_is_kept_while_the_disk_is_full() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pieces = (0..80)
        .map(|index| format!("part-{index:02} "))
        .collect::<Vec<_>>();
    let (first, second) = pieces.split_at(40);
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompt_at_most_once = false;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            chunks(first),
            Step::WaitFile {
                path: world.path("go-on").display().to_string(),
                timeout_ms: Some(20_000),
            },
            chunks(second),
            finish(),
        ],
    }];
    world.seed_fake_harness("writer", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "writer", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command)?;
    run.wait_stderr_count("Session: ", 1, 10).await?;
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER disk_is_full BEFORE INSERT ON session_events \
             WHEN NEW.payload LIKE '%part-%' \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            (),
        )
        .await?;
    run.write_line("write it down").await?;
    run.wait_stdout_text("part-39", 10).await?;
    run.wait_stderr_count("Cannot save the conversation: ", 1, 10)
        .await?;
    std::fs::write(world.path("go-on"), "")?;
    run.wait_stdout_text("part-79", 10).await?;
    connection.execute("DROP TRIGGER disk_is_full", ()).await?;
    run.wait_stderr_count("is saved again", 1, 10).await?;
    run.close_stdin();
    let code = run.wait_exit(15).await?;
    let stderr = run.stderr_text();
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stderr.matches("Cannot save the conversation").count(),
        1,
        "{stderr}"
    );
    let session_id = acpc_e2e::session_id_from_stderr(&stderr)
        .ok_or_else(|| anyhow::anyhow!("no session id in {stderr}"))?;
    let events = world.replay_events(&session_id, None).await;
    let saved: String = events
        .iter()
        .filter(|event| event["update"]["sessionUpdate"] == "agent_message_chunk")
        .filter_map(|event| event["update"]["content"]["text"].as_str())
        .collect();
    assert_eq!(saved, pieces.concat());
    assert_eq!(
        events.last().map(|event| event["kind"].clone()),
        Some("prompt_finished".into())
    );
    Ok(())
}

#[tokio::test]
async fn a_message_is_refused_with_a_word_while_the_disk_is_full() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answering = |expected: &str, steps: Vec<Step>| PromptScript {
        expect_text: Some(expected.into()),
        ack: None,
        steps,
    };
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompt_at_most_once = false;
    scenario.prompts = vec![
        answering(
            "first",
            vec![
                text("first answer"),
                finish(),
                Step::WaitFile {
                    path: world.path("disk-is-full").display().to_string(),
                    timeout_ms: Some(20_000),
                },
                text("a late word"),
            ],
        ),
        answering("second", vec![text("second answer"), finish()]),
    ];
    world.seed_fake_harness("writer", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "writer", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command)?;
    run.wait_stderr_count("Session: ", 1, 10).await?;
    run.write_line("first").await?;
    wait_for_finished_turn(&world).await?;
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER disk_is_full BEFORE INSERT ON session_events \
             WHEN NEW.kind <> 'prompt_finished' \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            (),
        )
        .await?;
    std::fs::write(world.path("disk-is-full"), "")?;
    run.wait_stderr_count("Cannot save the conversation: ", 1, 10)
        .await?;
    run.write_line("second").await?;
    run.wait_stderr_count("Not queued: database or disk is full", 1, 10)
        .await?;
    connection.execute("DROP TRIGGER disk_is_full", ()).await?;
    run.wait_stderr_count("is saved again", 1, 10).await?;
    run.write_line("second").await?;
    run.wait_stdout_text("second answer", 10).await?;
    run.close_stdin();
    let code = run.wait_exit(15).await?;
    assert_eq!(code, Some(0), "{}", run.stderr_text());
    Ok(())
}
