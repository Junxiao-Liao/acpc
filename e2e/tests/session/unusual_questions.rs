use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    ElicitStep, FakeVersion, PermissionOptionSpec, PermissionStep, PromptScript, Step, finish, text,
};
use acpc_e2e::interactive::InteractiveRun;
use serde_json::{Value, json};

use crate::approval_content::{ask_in_plain_mode, execute};

const OPEN_AT_MOST: usize = 1_024;

fn option(id: &str, kind: &str) -> PermissionOptionSpec {
    PermissionOptionSpec {
        option_id: id.into(),
        name: format!("{kind} {id}"),
        kind: kind.into(),
    }
}

async fn finished(mut run: InteractiveRun, world: &AcpcWorld) -> String {
    run.wait_stdout_text("finished", 20)
        .await
        .expect("finished");
    run.close_stdin();
    assert_eq!(run.wait_exit(15).await.expect("exit"), Some(0));
    world.assert_clean_fixture();
    run.stderr_text()
}

#[tokio::test]
async fn unusable_options_are_left_out_and_the_rest_can_be_answered() {
    let world = AcpcWorld::new();
    let long_id = "o".repeat(400);
    let unusable = [
        option("", "allow_once"),
        option("strange", "allow_everything"),
        option("twice", "allow_once"),
        option("twice", "reject_once"),
    ];
    let many = (0..40).map(|index| option(&format!("extra-{index}"), "strange"));
    let usable = [option(&long_id, "allow_once"), option("no", "reject_once")];
    let run_tool = Some(execute(&json!({"command": "make all"})));
    let mut run = ask_in_plain_mode(
        &world,
        vec![
            PermissionStep {
                id: "some".into(),
                tool_call: run_tool.clone(),
                options: unusable.iter().cloned().chain(many).chain(usable).collect(),
                expect_option_id: Some(long_id),
                ..PermissionStep::default()
            },
            PermissionStep {
                id: "none".into(),
                tool_call: run_tool,
                options: unusable.to_vec(),
                expect_outcome: Some("cancelled".into()),
                ..PermissionStep::default()
            },
        ],
    )
    .await;
    run.wait_stderr_count("$ make all", 1, 10)
        .await
        .expect("the request is shown");
    run.write_line("/approve").await.expect("approve");
    let stderr = finished(run, &world).await;
    assert_eq!(stderr.matches("$ make all").count(), 1, "{stderr}");
    let notice = "The agent asked for a permission that cannot be shown: Run it";
    assert_eq!(stderr.matches(notice).count(), 1, "{stderr}");
}

#[tokio::test]
async fn a_flood_of_requests_is_declined_and_named_once() {
    let world = AcpcWorld::new();
    let steps = (0..OPEN_AT_MOST + 3)
        .map(|index| PermissionStep {
            id: format!("tool-{index}"),
            tool_call: Some(execute(&json!({"command": format!("tool{index} run")}))),
            no_wait: index != OPEN_AT_MOST + 2,
            expect_outcome: Some("cancelled".into()),
            ..PermissionStep::default()
        })
        .collect();
    let run = ask_in_plain_mode(&world, steps).await;
    let stderr = finished(run, &world).await;
    let notice = "Too many open questions; further ones were declined";
    assert_eq!(stderr.matches(notice).count(), 1, "{stderr}");
}

fn question(id: &str, schema: Value) -> ElicitStep {
    ElicitStep {
        id: id.into(),
        mode: "form".into(),
        message: format!("Question {id}\nwith a second line"),
        requested_schema: Some(schema),
        ..ElicitStep::default()
    }
}

async fn asked(world: &AcpcWorld, questions: Vec<ElicitStep>) -> InteractiveRun {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.validate_prompt_shape = false;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: questions
            .into_iter()
            .map(Step::Elicit)
            .chain([text("finished"), finish()])
            .collect(),
    }];
    world.seed_fake_harness("asker", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "asker", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn plain acpc");
    run.write_line("go").await.expect("write prompt");
    run
}

#[tokio::test]
async fn an_unusual_form_is_shown_and_takes_a_long_answer() {
    let world = AcpcWorld::new();
    let regions = (0..40)
        .map(|index| json!({"const": format!("r{index}"), "title": format!("Region {index}")}))
        .chain([json!({"const": "r39", "title": "Region again"})])
        .collect::<Vec<_>>();
    let why = "because ".repeat(2_000);
    let mut form = question(
        "form",
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "target region": {"type": "string", "enum": ["r1"], "oneOf": regions, "x-ui": 1},
                "why": {"type": "string"},
                "address": {"type": "object", "properties": {}},
            },
            "required": ["target region", "target region"],
        }),
    );
    form.expect_action = Some("accept".into());
    form.expect_content = Some(json!({"target region": "r39", "why": why}));
    let mut run = asked(&world, vec![form]).await;
    run.wait_stderr_count("target region (string, required", 1, 10)
        .await
        .expect("the question is shown");
    let shown = run.stderr_text();
    assert!(shown.contains("| Region 39 (r39)"), "{shown}");
    assert!(!shown.contains("Region again"), "{shown}");
    assert!(!shown.contains("- address"), "{shown}");
    let answer = |why: &str| format!("/answer {}", json!({"target region": "r39", "why": why}));
    run.write_line(&answer(&"x".repeat(300 * 1024)))
        .await
        .expect("too long answer");
    run.wait_stderr_count("The answer is too long: 301 KB of 256 KB", 1, 10)
        .await
        .expect("size and limit are named");
    run.write_line(&answer(&why)).await.expect("long answer");
    finished(run, &world).await;
}

#[tokio::test]
async fn a_form_that_cannot_be_shown_is_named_once() {
    let world = AcpcWorld::new();
    let impossible = |id: &str| {
        let mut form = question(
            id,
            json!({
                "type": "object",
                "properties": {"address": {"type": "object", "properties": {}}},
                "required": ["address"],
            }),
        );
        form.message = "Where to?".into();
        form.expect_error_code = Some(-32602);
        form
    };
    let run = asked(&world, vec![impossible("first"), impossible("second")]).await;
    let stderr = finished(run, &world).await;
    let notice = "The agent asked something that cannot be shown: Where to?";
    assert_eq!(stderr.matches(notice).count(), 1, "{stderr}");
    assert!(!stderr.contains("Question:"), "{stderr}");
}
