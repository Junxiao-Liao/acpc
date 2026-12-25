use acpc_e2e::acpc_world::{AcpcWorld, Completed, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeVersion, PromptScript, Scenario, Step, finish, text,
};
use serde_json::{Value, json};

const QUESTION: &str = "how tall is the tower";
const PAGE: &str = "https://example.com/tower";
const REPORT: &str = "# how tall is the tower\n\n*No citation was checked.*\n\nIt is 330 metres tall [1].\n\n## Sources\n\n1. [The tower](https://example.com/tower)";

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        steps,
        ..PromptScript::default()
    }
}

fn answering(world: &AcpcWorld) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V1);
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    let passage = json!({
        "action":"save_passage",
        "url":PAGE,
        "title":"The tower",
        "excerpt":"\u{1b}[31mThe tower is 330 metres tall.",
    });
    scenario.prompts_by_task = [(
        QUESTION.to_owned(),
        vec![
            script(vec![
                Step::Update {
                    update: json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":"open",
                        "title":"Fetch",
                        "kind":"fetch",
                        "status":"completed",
                        "rawInput":{"url":PAGE},
                        "content":[{"type":"content","content":{"type":"text","text":"The tower is 330 metres tall."}}],
                    }),
                },
                text(format!("```acpc-delegate\n{passage}\n```")),
                finish(),
            ]),
            script(vec![text("It is \u{1b}[31m330 metres tall [p1]."), finish()]),
        ],
    )]
    .into();
    scenario.prompts = vec![script(vec![text("an ordinary answer"), finish()])];
    scenario
}

async fn researched(world: &AcpcWorld) -> (Completed, String) {
    world.seed_fake_harness("lead", &answering(world));
    let completed = world
        .prompt_extra(
            "lead",
            "/deep-research how tall is the tower",
            &["--allow-web"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);
    let session = completed.session_id().expect("session id");
    (completed, session)
}

#[tokio::test]
async fn the_report_is_the_only_output_and_part_of_the_session() {
    let world = AcpcWorld::new();
    let (completed, session) = researched(&world).await;
    assert_eq!(completed.stdout.replace("[31m", ""), format!("{REPORT}\n"));
    assert!(!completed.stdout.contains('\u{1b}'), "{}", completed.stdout);
    assert!(!completed.stderr.contains(QUESTION), "{}", completed.stderr);
    assert!(world.harness_closed());

    let next = world
        .run(&["--resume", &session, "--prompt", "thank you"], 15)
        .await;
    assert!(next.success(), "{}", next.stderr);
    assert_eq!(next.stdout, "an ordinary answer");
}

#[tokio::test]
async fn a_request_without_a_question_starts_nothing() {
    for prompt in [
        "/deep-research",
        "/deep-research --deep",
        "/deep-research --fast how tall is the tower",
    ] {
        let world = AcpcWorld::new();
        world.seed_fake_harness("lead", &answering(&world));
        let completed = world.prompt("lead", prompt).await;
        assert_eq!(completed.code, Some(1), "{prompt}");
        assert!(completed.stdout.is_empty(), "{}", completed.stdout);
        assert!(
            completed
                .stderr
                .contains("/deep-research [--deep] <question>"),
            "{}",
            completed.stderr
        );
    }
}

#[tokio::test]
async fn other_prompts_are_ordinary_text() {
    let world = AcpcWorld::new();
    let mut scenario = answering(&world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("/deep-researcher please".into()),
        ack: None,
        steps: vec![text("an ordinary answer"), finish()],
    }];
    world.seed_fake_harness("lead", &scenario);
    let completed = world.prompt("lead", "/deep-researcher please").await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "an ordinary answer");
    world.assert_clean_fixture();
}

#[tokio::test]
async fn a_deep_run_is_recorded_as_deep() {
    let world = AcpcWorld::new();
    world.seed_fake_harness("lead", &answering(&world));
    let completed = world
        .prompt_extra(
            "lead",
            "/deep-research --deep how tall is the tower",
            &["--allow-web"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);
    let session = completed.session_id().expect("session id");
    let events = world.replay_events(&session, None).await;
    let submitted: Vec<&Value> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .collect();
    assert_eq!(submitted.len(), 1);
    assert_eq!(submitted[0]["text"], QUESTION);
    assert_eq!(submitted[0]["research"], json!({"depth":"deep"}));
}
