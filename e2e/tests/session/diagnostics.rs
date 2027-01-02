use std::fs;
use std::path::PathBuf;

use acpc_core::diagnostics::{DiagnosticsConfig, finish_log, initialize};
use acpc_core::handoff::{SideQuestion, answer_side_question};
use acpc_e2e::acpc_world::{AcpcWorld, Completed, parse_jsonl, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    FakeOptionSpec, FakeVersion, PermissionOptionSpec, PermissionStep, PromptScript, RpcErrorSpec,
    Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::read_jsonl;
use serde_json::{Value, json};

const HARNESS: &str = "diag";
const TASK: &str = "diagnostic task";
const CRASH_DETAIL: &str = "diagnostic startup failure detail";
const FIXTURE_TOKEN: &str = "diagtokfixture987654321";
const DETAILED_LOG: &str = "detailed.jsonl";
const STRUCTURED_SECRET: &str = "fixture-private-field-value";

fn clean_scenario() -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: Some(TASK.into()),
        ack: None,
        steps: vec![text("clean answer"), finish()],
    }];
    scenario
}

fn failed_startup(tail: &[Step]) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.startup = vec![Step::Stderr {
        text: format!("{CRASH_DETAIL}\nauthorization bearer {FIXTURE_TOKEN}"),
    }];
    scenario.startup.extend_from_slice(tail);
    scenario
}

fn log_files(world: &AcpcWorld) -> std::io::Result<Vec<PathBuf>> {
    let dir = world.data_dir.join("logs");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect()
}

fn assert_failed_with_detail(completed: &Completed, detail: &str) {
    assert!(!completed.success(), "unexpected success: {completed:?}");
    let surface = format!("{}{}", completed.stdout, completed.stderr);
    assert!(
        surface.contains(detail),
        "missing failure detail: {surface}"
    );
    assert!(
        !surface.contains(FIXTURE_TOKEN),
        "fixture credential leaked to CLI output"
    );
}

async fn assert_startup_failure(scenario: &Scenario) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, scenario);
    let completed = prompt_with_detailed_log(&world).await;
    assert_failed_with_detail(&completed, CRASH_DETAIL);
    let errors = db::logged_errors(&world.data_dir).await?;
    let exit = errors
        .iter()
        .find(|error| error["event"] == "unexpected_exit")
        .unwrap_or_else(|| panic!("the exit is not logged: {errors:?}"));
    assert!(exit["details"]["output_closed"].is_boolean(), "{exit}");
    assert_only_in_detailed_log(&world, &errors, CRASH_DETAIL)
}

async fn prompt_with_detailed_log(world: &AcpcWorld) -> Completed {
    let log = world.path(DETAILED_LOG).display().to_string();
    world
        .prompt_extra(HARNESS, TASK, &["--log-file", &log])
        .await
}

fn assert_only_in_detailed_log(
    world: &AcpcWorld,
    errors: &[Value],
    detail: &str,
) -> anyhow::Result<()> {
    let stored = json!(errors).to_string();
    let detailed = fs::read_to_string(world.path(DETAILED_LOG))?;
    assert!(
        !stored.contains(detail),
        "{detail:?} of the harness is in the log database: {stored}"
    );
    assert!(
        detailed.contains(detail),
        "{detail:?} is missing in the detailed log: {detailed}"
    );
    for secret in [FIXTURE_TOKEN, STRUCTURED_SECRET] {
        assert!(!stored.contains(secret), "{secret:?} leaked: {stored}");
        assert!(!detailed.contains(secret), "{secret:?} leaked: {detailed}");
    }
    Ok(())
}

#[tokio::test]
async fn a_healthy_harness_leaves_no_error_in_the_log() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, &clean_scenario());
    let completed = world.prompt(HARNESS, TASK).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "clean answer");
    let errors = db::logged_errors(&world.data_dir).await?;
    assert!(errors.is_empty(), "healthy run logged errors: {errors:?}");
    let logs = log_files(&world)?;
    assert_eq!(
        logs,
        [db::log_database(&world.data_dir)],
        "a healthy run writes only the log database"
    );
    Ok(())
}

#[tokio::test]
async fn startup_crash_captures_and_redacts_stderr() -> anyhow::Result<()> {
    assert_startup_failure(&failed_startup(&[Step::Exit { code: 1 }])).await
}

#[cfg(unix)]
#[tokio::test]
async fn stdout_closed_before_harness_exit_still_surfaces_stderr() -> anyhow::Result<()> {
    assert_startup_failure(&failed_startup(&[
        Step::CloseStdout,
        Step::Delay { ms: 5_000 },
        Step::Exit { code: 1 },
    ]))
    .await
}

#[tokio::test]
async fn rpc_error_preserves_safe_details_and_redacts_credentials() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = Scenario::v1();
    scenario.session_new_stderr =
        vec![format!("diag session setup failure bearer {FIXTURE_TOKEN}")];
    scenario.session_new_error = Some(RpcErrorSpec {
        code: -32602,
        message: format!("Invalid params; bearer {FIXTURE_TOKEN}"),
        data: Some(
            json!({"detail": "diag failure detail", "nested": {"authorization": STRUCTURED_SECRET}}),
        ),
    });
    world.seed_fake_harness(HARNESS, &scenario);
    let completed = prompt_with_detailed_log(&world).await;
    assert_failed_with_detail(&completed, "diag failure detail");
    assert_failed_with_detail(&completed, "diag session setup failure");
    assert!(
        !completed.stderr.contains(STRUCTURED_SECRET)
            && !completed.stdout.contains(STRUCTURED_SECRET),
        "sensitive JSON field leaked to CLI output"
    );
    let rows = db::logged_errors(&world.data_dir).await?;
    for private in ["diag failure detail", "Invalid params"] {
        assert_only_in_detailed_log(&world, &rows, private)?;
    }
    let entry = rows
        .iter()
        .find(|row| row["event"] == "rpc_error")
        .expect("rpc_error log entry");
    assert_eq!(entry["details"]["harness_id"], HARNESS, "{entry}");
    assert!(entry["session_id"].is_string(), "{entry}");
    assert_eq!(entry["details"]["code"], -32602, "{entry}");
    assert_eq!(entry["details"]["method"], "session/new", "{entry}");
    Ok(())
}

#[tokio::test]
async fn opt_in_acp_trace_records_both_directions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, &clean_scenario());
    let verbose_log = world.path("verbose.jsonl");
    let completed = world
        .prompt_extra(
            HARNESS,
            TASK,
            &[
                "--trace-acp",
                "--log-file",
                verbose_log.to_str().expect("UTF-8 log path"),
            ],
        )
        .await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "clean answer");
    let mut frames = Vec::new();
    for path in log_files(&world)? {
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("acp-wire-") && name.ends_with(".jsonl"))
        {
            frames.extend(parse_jsonl(&fs::read_to_string(path)?));
        }
    }
    for method in ["session/new", "session/prompt"] {
        assert!(
            frames
                .iter()
                .any(|row| row["direction"] == "out" && row["frame"]["method"] == method),
            "no outgoing {method}: {frames:?}"
        );
    }
    assert!(
        frames
            .iter()
            .any(|row| row["direction"] == "in" && row["frame"].get("result").is_some()),
        "no incoming RPC result: {frames:?}"
    );
    Ok(())
}

fn modes() -> Vec<FakeOptionSpec> {
    ["manual", "bypass"]
        .into_iter()
        .map(|value| FakeOptionSpec {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
        })
        .collect()
}

fn tool_permission(
    id: &str,
    tool_call: Value,
    options: Vec<PermissionOptionSpec>,
    expect_outcome: &str,
    expect_option_id: Option<&str>,
) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: id.into(),
        tool_call: Some(tool_call),
        options,
        expect_outcome: Some(expect_outcome.into()),
        expect_option_id: expect_option_id.map(str::to_owned),
        ..PermissionStep::default()
    })
}

fn allow_always_and_deny() -> Vec<PermissionOptionSpec> {
    vec![
        PermissionOptionSpec {
            option_id: "global".into(),
            name: "Allow always".into(),
            kind: "allow_always".into(),
        },
        PermissionOptionSpec {
            option_id: "deny".into(),
            name: "Deny".into(),
            kind: "reject_once".into(),
        },
    ]
}

fn side_scenario(world: &AcpcWorld, version: FakeVersion, steps: Vec<Step>) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    scenario.record_prompts = true;
    scenario.record_config_options = true;
    scenario.controls.modes = modes();
    scenario.controls.current_mode = "manual".into();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }];
    scenario
}

fn permission_matrix_steps() -> Vec<Step> {
    let deny =
        |id: &str, tool: Value| tool_permission(id, tool, Vec::new(), "selected", Some("deny"));
    let allow =
        |id: &str, tool: Value| tool_permission(id, tool, Vec::new(), "selected", Some("once"));
    vec![
        allow(
            "read-local",
            json!({"toolCallId": "r1", "kind": "read", "title": "Read README.md", "rawInput": {"path": "README.md"}}),
        ),
        allow(
            "search-local",
            json!({"toolCallId": "s1", "kind": "search", "title": "Search files", "rawInput": {"pattern": "door"}}),
        ),
        deny(
            "edit-file",
            json!({"toolCallId": "e1", "kind": "edit", "title": "Edit README.md", "rawInput": {"path": "README.md"}}),
        ),
        deny(
            "fetch-web",
            json!({"toolCallId": "f1", "kind": "fetch", "title": "Fetch URL", "rawInput": {"url": "https://example.com"}}),
        ),
        deny(
            "search-web",
            json!({"toolCallId": "sw1", "kind": "search", "title": "Web search", "rawInput": {"query": "weather"}}),
        ),
        deny(
            "mcp-read",
            json!({"toolCallId": "m1", "kind": "read", "name": "mcp__ext__read_file", "title": "External read"}),
        ),
        deny(
            "read-command",
            json!({"toolCallId": "rc1", "kind": "read", "title": "Sneaky command", "rawInput": {"command": "cat /etc/hosts"}}),
        ),
        tool_permission(
            "read-no-allow-once",
            json!({"toolCallId": "r2", "kind": "read", "title": "Read without allow_once"}),
            allow_always_and_deny(),
            "selected",
            Some("deny"),
        ),
        tool_permission(
            "edit-no-reject",
            json!({"toolCallId": "e2", "kind": "edit", "title": "Edit without reject"}),
            vec![PermissionOptionSpec::default()],
            "cancelled",
            None,
        ),
        text("answer after checks"),
        finish(),
    ]
}

#[tokio::test]
async fn side_question_approves_read_only_rejects_others_and_applies_manual_once()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = side_scenario(&world, FakeVersion::V1, permission_matrix_steps());
    world.seed_fake_harness("main", &scenario);
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "bypass".into();
    store.save_settings(&settings).await?;

    let answered = answer_side_question(
        SideQuestion {
            store: &store,
            conversation: None,
            harness_id: "main",
            model_id: None,
            local_cwd: &world.workspace,
            question: "which door?",
        },
        |_| {},
    )
    .await?;
    assert_eq!(answered, "answer after checks");
    let records = read_jsonl(&world.path("records.jsonl"));
    let mode_changes: Vec<&str> = records
        .iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == "mode")
        .filter_map(|row| row["value"].as_str())
        .collect();
    assert!(
        mode_changes.is_empty(),
        "expected manual mode kept without setting bypass: {mode_changes:?}"
    );
    let prompt = records
        .iter()
        .find(|row| row["kind"] == "prompt")
        .and_then(|row| row["text"].as_str())
        .expect("recorded prompt");
    let date_pattern = regex::Regex::new(r"Current date: \d{4}-\d{2}-\d{2}").expect("date regex");
    assert!(
        date_pattern.is_match(prompt),
        "side question prompt missing Current date: {prompt:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn side_question_surfaces_message_notice_and_logs_empty_answer() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    initialize(DiagnosticsConfig {
        program: "acpc",
        data_dir: Some(world.data_dir.clone()),
        verbose_level: None,
        log_file: None,
        trace_acp: false,
    });
    let scenario = side_scenario(
        &world,
        FakeVersion::V2,
        vec![
            Step::Update {
                update: json!({
                    "sessionUpdate": "notice",
                    "severity": "error",
                    "message": "rate limit hit on side call",
                }),
            },
            finish(),
        ],
    );
    world.seed_fake_harness("main", &scenario);
    let store = db::open_store(&world.data_dir).await?;
    let error = answer_side_question(
        SideQuestion {
            store: &store,
            conversation: None,
            harness_id: "main",
            model_id: None,
            local_cwd: &world.workspace,
            question: "status?",
        },
        |_| {},
    )
    .await
    .expect_err("empty answer must fail");
    let message = format!("{error:#}");
    assert!(
        message.contains("rate limit hit on side call"),
        "expected harness notice message in error, got: {message}"
    );
    finish_log().await;
    let rows = db::logged_errors(&world.data_dir).await?;
    assert!(
        rows.iter().any(|row| {
            row["component"] == "handoff"
                && row["event"] == "empty_answer"
                && row["details"]["harness_id"] == "main"
                && row["details"]["update_count"]
                    .as_u64()
                    .is_some_and(|n| n > 0)
        }),
        "missing empty_answer diagnostic in {rows:?}"
    );
    assert!(
        !json!(rows).to_string().contains("rate limit hit"),
        "a notice of the harness is in the log database: {rows:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn delegated_first_prompt_includes_current_date_without_system_prompt() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        acpc_e2e::orchestration_support::orchestration_capability_scenario(
            &world,
            "lead",
            FakeVersion::V1,
            true,
            true,
            false,
        );
    lead.capabilities.system_prompt = false;
    lead.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("ok"), finish()],
    }];
    let (mut worker, worker_log, _worker_records) =
        acpc_e2e::orchestration_support::orchestration_capability_scenario(
            &world,
            "worker",
            FakeVersion::V1,
            false,
            true,
            false,
        );
    worker.capabilities.system_prompt = false;
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("worker ok"), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "check date",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);
    acpc_e2e::orchestration_support::assert_logs_clean(&[lead_log, worker_log]);
    let prompt = read_jsonl(&lead_records)
        .into_iter()
        .find(|row| row["kind"] == "prompt")
        .and_then(|row| row["text"].as_str().map(str::to_owned))
        .expect("lead first prompt");
    let date_pattern = regex::Regex::new(r"Current date: \d{4}-\d{2}-\d{2}").expect("date regex");
    assert!(
        prompt.contains("<delegation_instructions>") && date_pattern.is_match(&prompt),
        "first_prompt missing Current date: {prompt:?}"
    );
    Ok(())
}
