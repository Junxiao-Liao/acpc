use std::collections::BTreeMap;

use super::*;
use acpc_e2e::db_fixtures::{scalar_count, table_names_in, user_version_of};
use acpc_e2e::host_client::launch_host;
use acpc_e2e::process::CliSession;

const QUESTION: &str = "a question nobody may find in the log";
const ANSWER: &str = "an answer nobody may find in the log";
const COMMAND: &str = "cat private-notes.txt";
const TIME_OF_THE_TOOL: Duration = Duration::from_millis(150);
const STARTED_TOOLS: &str =
    "SELECT COUNT(*) FROM session_events WHERE payload LIKE '%\"sessionUpdate\":\"tool_call\"%'";

#[tokio::test]
async fn a_turn_leaves_its_timings_and_nothing_of_the_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let tool_may_end = world.path("tool-may-end");
    let update = |update: Value| Step::Update { update };
    let steps = vec![
        update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "run", "kind": "execute",
            "title": COMMAND, "rawInput": {"command": COMMAND}}),
        ),
        Step::WaitFile {
            path: tool_may_end.display().to_string(),
            timeout_ms: None,
        },
        update(
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "run",
            "status": "failed", "content": [{"type": "content",
                "content": {"type": "text", "text": ANSWER}}]}),
        ),
        text(ANSWER),
        finish(),
    ];
    world.seed_fake_harness(WORKING, &answering(steps));
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--harness", WORKING, "--prompt", QUESTION]);
    let program = CliSession::spawn_command(command)?;
    wait_until("the start of the tool in the history", async || {
        let started = scalar_count(&world.data_dir, STARTED_TOOLS).await?;
        anyhow::ensure!(started == 1, "{started} tools started");
        Ok(())
    })
    .await?;
    tokio::time::sleep(TIME_OF_THE_TOOL).await;
    std::fs::write(&tool_may_end, "")?;
    let ended = program.wait_exit(30).await?;
    assert!(ended.success(), "{}", ended.stderr);

    let log = open_log(&world).await?;
    let timings: BTreeMap<String, (i64, i64, i64, i64)> = log
        .query(
            "SELECT operation, SUM(times), SUM(failures), SUM(total_us), MAX(longest_us)
                FROM hourly_timings
                WHERE run_id IN (SELECT run_id FROM hourly_timings WHERE operation = 'turn')
                GROUP BY operation",
            (),
        )
        .await?
        .map(|row| {
            Ok((
                row.get(0)?,
                (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
            ))
        })
        .collect::<anyhow::Result<_>>()?;
    for operation in [
        "program_start",
        "turn",
        "harness_start",
        "harness_prompt",
        "context_assembly",
    ] {
        let (times, failures, total, longest) = timings[operation];
        assert_eq!((times, failures), (1, 0), "{operation}: {timings:?}");
        assert!(total > 0 && total == longest, "{operation}: {timings:?}");
    }
    let (times, failures, total, _) = timings["tool_call"];
    assert_eq!((times, failures), (1, 1), "{timings:?}");
    assert!(
        u128::try_from(total)? >= TIME_OF_THE_TOOL.as_micros(),
        "{timings:?}"
    );
    assert!(timings["session_write"].0 > 1, "{timings:?}");

    let mut runs = log
        .query(
            "SELECT program, version, platform, process_id, ended_at_ms - started_at_ms,
                dropped_records FROM program_runs
                WHERE id IN (SELECT run_id FROM hourly_timings WHERE operation = 'turn')",
            (),
        )
        .await?;
    let run = runs.next().expect("a program run");
    assert!(
        runs.next().is_none(),
        "only the prompt is a run with a turn"
    );
    assert_eq!(run.get::<String>(0)?, "acpc");
    assert!(run.get::<String>(1)?.contains('.'), "a version");
    assert!(run.get::<String>(2)?.starts_with(std::env::consts::OS));
    assert!(run.get::<i64>(3)? > 0, "a process id");
    assert!(run.get::<Option<i64>>(4)?.is_some_and(|took| took > 0));
    assert_eq!(run.get::<i64>(5)?, 0, "no record was dropped");

    let bytes = std::fs::read(database(&world))?;
    for private in [QUESTION, ANSWER, COMMAND] {
        assert!(
            !bytes
                .windows(private.len())
                .any(|part| part == private.as_bytes()),
            "{private:?} is in the log database"
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_tables_have_the_agreed_names() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    assert_eq!(user_version_of(&database(&world)).await?, 1);
    assert_eq!(
        table_names_in(&database(&world)).await?,
        [
            "cpu_profiles",
            "errors",
            "hourly_timings",
            "program_runs",
            "slow_operations"
        ]
    );
    assert_private(&world)
}

#[cfg(unix)]
fn assert_private(world: &AcpcWorld) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let file = std::fs::metadata(database(world))?.permissions().mode();
    let folder = std::fs::metadata(world.data_dir.join("logs"))?
        .permissions()
        .mode();
    assert_eq!((file & 0o777, folder & 0o777), (0o600, 0o700));
    Ok(())
}

#[cfg(not(unix))]
fn assert_private(_world: &AcpcWorld) -> anyhow::Result<()> {
    Ok(())
}

#[tokio::test]
async fn requests_to_the_host_are_timed_by_route() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, _) = launch_host(&world, true).await?;
    for _ in 0..3 {
        assert!(client.get("/api/harnesses").await?.ok());
    }
    fail_in_host(&client).await?;
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    let log = open_log(&world).await?;
    let requests = "SELECT SUM(times) FROM hourly_timings WHERE operation = 'http_request'";
    assert_eq!(number(&log, requests).await?, 4);
    let hosts = "SELECT COUNT(*) FROM program_runs
        WHERE program = 'acpc-host' AND ended_at_ms IS NOT NULL";
    assert_eq!(number(&log, hosts).await?, 1);
    Ok(())
}

#[tokio::test]
async fn secrets_and_contents_stay_out_of_errors() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let token = "abcdefghij0123456789";
    let odd = Step::StdoutLine {
        text: format!("odd line with {ANSWER}"),
    };
    world.seed_fake_harness(WORKING, &answering(vec![odd, text("fine"), finish()]));
    let completed = world.prompt(WORKING, QUESTION).await;
    assert!(completed.success(), "{completed:?}");
    let mut broken = Scenario::v1();
    broken.startup = vec![
        Step::Stderr {
            text: format!("api_key={token}\nsending {ANSWER}"),
        },
        Step::Exit { code: 7 },
    ];
    world.seed_fake_harness_as(BROKEN, &broken, false);
    fail_once(&world).await;

    let errors = logged_errors(&world.data_dir).await?;
    for event in ["skipped_line", "unexpected_exit"] {
        assert!(
            errors.iter().any(|error| error["event"] == event),
            "{event} is not logged: {errors:?}"
        );
    }
    let all = json!(errors).to_string();
    for private in [ANSWER, QUESTION, token] {
        assert!(!all.contains(private), "{private:?} is in {all}");
    }
    Ok(())
}

#[tokio::test]
async fn a_slow_request_is_kept_with_its_route() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut slow = Scenario::v1();
    slow.startup = vec![Step::Delay { ms: 2_100 }, Step::Exit { code: 7 }];
    world.seed_fake_harness(BROKEN, &slow);
    let (host, client, _) = launch_host(&world, true).await?;
    fail_in_host(&client).await?;
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    let log = open_log(&world).await?;
    let stored: Vec<(String, String, i64, i64)> = log
        .query(
            "SELECT operation, subject, duration_ms, failed FROM slow_operations WHERE operation = 'http_request'",
            (),
        )
        .await?
        .map(|row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
        .collect::<anyhow::Result<_>>()?;
    let [(operation, subject, took, failed)] = stored.as_slice() else {
        anyhow::bail!("one slow operation was expected: {stored:?}");
    };
    assert_eq!(
        (operation.as_str(), subject.as_str(), *failed),
        ("http_request", "POST /api/sessions", 1)
    );
    assert!(*took >= 2_100, "{stored:?}");
    Ok(())
}
