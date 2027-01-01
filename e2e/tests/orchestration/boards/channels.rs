use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, WorkerCommandStep, finish, text};
use acpc_e2e::orchestration_support::orchestration_capability_scenario;
use acpc_e2e::orchestration_support::surface::surface_request;
use serde_json::{Value, json};

use super::*;

async fn on_channel(
    http: bool,
    stdio: bool,
    prompts: impl FnOnce(Step) -> Vec<PromptScript>,
) -> Vec<Value> {
    let world = AcpcWorld::new();
    let [told] = signals(&world, ["told"]);
    let delegate_and_post = vec![
        call("delegate", json!({"tasks":[member("alpha")]}), "delegated"),
        call(
            "message_subagent",
            json!({"handle":"board:facts","message":"use IPv6"}),
            "messaged",
        ),
        mark(&told),
        finish(),
    ];
    let (mut worker, _, _) =
        orchestration_capability_scenario(&world, "worker", FakeVersion::V1, true, http, stdio);
    if !http && !stdio {
        worker.expect_delegation_env = None;
    }
    worker.prompts = prompts(wait(&told));
    run(
        &world,
        &lead(&world, delegate_and_post),
        &worker,
        "share it",
    )
    .await;
    let posts = acpc_e2e::db_fixtures::scalar_count(
        &world.data_dir,
        "SELECT COUNT(*) FROM board_posts WHERE author = 'alpha' AND text = 'port is 4000'",
    )
    .await
    .expect("board posts");
    assert_eq!(posts, 1);
    records(&world, "worker")
}

fn asked_for_a_swarm(tasks: &Value) -> Vec<Step> {
    let command = |args: Vec<String>, refusal: Option<&str>| {
        Step::WorkerCommand(WorkerCommandStep {
            args,
            expect_success: refusal.is_none(),
            expect_stderr_contains: refusal.map(str::to_owned),
            ..WorkerCommandStep::default()
        })
    };
    let delegate = |json: &Value| {
        [
            "delegate",
            "--board",
            BOARD,
            "--tasks-json",
            &json.to_string(),
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let named_twice = json!({"tasks":tasks,"board":"other"});
    vec![
        command(
            delegate(&named_twice),
            Some("give the board as --board or in the JSON, not both"),
        ),
        command(delegate(tasks), None),
        finish(),
    ]
}

#[tokio::test]
async fn a_lead_without_mcp_names_one_board_for_all_tasks() {
    let tasks = json!([
        {"label":"alpha","task":"alpha task"},
        {"label":"beta","task":"beta task"},
    ]);
    let block = json!({"action":"delegate","tasks":tasks,"board":BOARD});
    let in_text = vec![text(format!("```acpc-delegate\n{block}\n```")), finish()];
    for steps in [asked_for_a_swarm(&tasks), in_text] {
        let world = AcpcWorld::new();
        let mut lead = lead(&world, steps);
        lead.capabilities.mcp_http = false;
        lead.expect_delegation_env = None;
        lead.expect_plain_mcp_boundary = true;
        let done = || vec![script(vec![text("done"), finish()])];
        let scripts = vec![("alpha", done()), ("beta", done())];
        let worker = workers(&world, FakeVersion::V1, scripts);
        run(&world, &lead, &worker, "find the port with a swarm").await;
        let members = acpc_e2e::db_fixtures::scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM board_members JOIN boards USING (board_id) WHERE name = 'facts'",
        )
        .await
        .expect("board members");
        assert_eq!(members, 2);
    }
}

fn offered(rows: &[Value]) -> Vec<&str> {
    rows.iter()
        .find(|row| row["kind"] == "tools")
        .and_then(|row| row["response"]["result"]["tools"].as_array())
        .expect("offered tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect()
}

#[tokio::test]
async fn a_member_posts_and_reads_over_both_mcp_transports() {
    for (http, stdio) in [(true, false), (false, true)] {
        let rows = on_channel(http, stdio, |told| {
            vec![script(vec![
                told,
                surface_request("tools/list", "tools"),
                call("post", json!({"text":"port is 4000"}), "posted"),
                call("read_board", json!({}), "read"),
                call("post", json!({"text":"noted"}), "posted_again"),
                text("alpha is done"),
                finish(),
            ])]
        })
        .await;
        assert_eq!(offered(&rows), ["post", "read_board"]);
        assert_eq!(json_answer(&rows, "posted"), json!({"number":2,"unread":1}));
        let read = json_answer(&rows, "read");
        assert_eq!(
            read["posts"],
            json!([{"number":1,"from":"lead","text":"use IPv6"}])
        );
        assert_eq!(read["members"], json!(["lead", "alpha"]));
        assert_eq!(json_answer(&rows, "posted_again"), json!({"number":3}));
    }
}

#[tokio::test]
async fn a_member_posts_and_reads_with_the_worker_command() {
    let command = |args: &[&str], kind: &str| {
        Step::WorkerCommand(WorkerCommandStep {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            save_stdout_as: Some(kind.into()),
            record_as: Some(kind.into()),
            ..WorkerCommandStep::default()
        })
    };
    let rows = on_channel(false, false, |told| {
        vec![script(vec![
            told,
            command(&["post", "port is 4000"], "posted"),
            command(&["read-board", "--after", "0"], "read"),
            text("alpha is done"),
            finish(),
        ])]
    })
    .await;
    let output = |kind: &str| {
        rows.iter()
            .find(|row| row["kind"] == kind)
            .expect("recorded command")
            .to_string()
    };
    let posted = output("posted");
    assert!(
        posted.contains("number") && posted.contains("unread"),
        "{posted}"
    );
    assert!(output("read").contains("port is 4000"), "{rows:#?}");
}

#[tokio::test]
async fn a_member_posts_and_reads_with_text_blocks() {
    let block = |operation: Value| {
        vec![
            text(format!("```acpc-delegate\n{operation}\n```")),
            finish(),
        ]
    };
    let rows = on_channel(false, false, |told| {
        let mut first = vec![told];
        first.extend(block(json!({"action":"post","text":"port is 4000"})));
        vec![
            script(first),
            script(block(json!({"action":"read_board","after":0}))),
            script(vec![text("alpha is done"), finish()]),
        ]
    })
    .await;
    let prompts = prompts(&rows);
    assert_eq!(prompts.len(), 3, "{prompts:#?}");
    assert!(prompts[1].contains(r#""unread":1"#), "{prompts:#?}");
    assert!(prompts[2].contains("port is 4000"), "{prompts:#?}");
}
