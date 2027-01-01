use acpc_e2e::fake_acp_spec::WorkerCommandStep;
use acpc_e2e::orchestration_support::surface::{surface_request, tool_copy};

use acpc_e2e::orchestration_support::research::*;

const REPORT: &str = "The tower stands in Paris [p1].";

pub(super) fn channel(world: &AcpcWorld, mcp_http: bool, mcp_stdio: bool) -> Scenario {
    let (mut scenario, _, _) = orchestration_capability_scenario(
        world,
        "lead",
        FakeVersion::V1,
        true,
        mcp_http,
        mcp_stdio,
    );
    if !mcp_http && !mcp_stdio {
        scenario.expect_delegation_env = None;
    }
    checker(&mut scenario, "1 yes");
    scenario
}

pub(super) fn worker_command(args: &[&str], record_as: &str) -> Step {
    Step::WorkerCommand(WorkerCommandStep {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        record_as: Some(record_as.into()),
        expect_success: true,
        ..WorkerCommandStep::default()
    })
}

fn names(row: &Value) -> Vec<&str> {
    row["response"]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect()
}

fn told<'a>(rows: &'a [Value], marker: &str) -> &'a str {
    rows.iter()
        .filter(|row| row["kind"] == "session_new")
        .filter_map(|row| row["system_text"].as_str())
        .find(|text| text.contains(marker))
        .expect("system prompt")
}

fn assert_report(completed: &Completed) {
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(
        completed.stdout,
        format!(
            "# The tower\n\nThe tower stands in Paris [1].\n\n## Sources\n\n1. [The tower]({PAGE})\n"
        )
    );
}

fn assert_mcp_surface(rows: &[Value]) {
    let row = |kind: &str| {
        rows.iter()
            .find(|row| row["kind"] == kind)
            .expect("record of the tool server")
    };
    assert_eq!(
        names(row("lead_tools")),
        [
            "delegate",
            "message_subagent",
            "resolve_subagent_review",
            "cancel_subagent",
            "set_plan",
            "save_passage",
            "publish_report",
        ]
    );
    assert_eq!(names(row("researcher_tools")), ["save_passage"]);
    for tool in row("lead_tools")["response"]["result"]["tools"]
        .as_array()
        .expect("tools")
    {
        jsonschema::draft202012::meta::validate(&tool["inputSchema"]).expect("tool schema");
        let name = tool["name"].as_str().expect("tool name");
        let changes_nothing = ["set_plan", "save_passage", "publish_report"].contains(&name);
        assert_eq!(
            tool["annotations"]["readOnlyHint"] == true,
            changes_nothing,
            "{tool}"
        );
    }
    let (_, _, delegation) = tool_copy("delegate");
    let (_, _, saving) = tool_copy("save_passage");
    let (delegation, saving) = (delegation.expect("text"), saving.expect("text"));
    let server = |kind: &str| row(kind)["response"]["result"]["instructions"].clone();
    assert_eq!(server("lead_server"), format!("{delegation}\n{saving}"));
    assert_eq!(server("researcher_server"), saving);
    assert_eq!(
        answers(rows, "refused"),
        [
            "Unknown tool: set_plan",
            "worker tiers cannot delegate further"
        ]
    );
    let lead = told(rows, "Lead one research run and publish a cited report.");
    assert!(lead.contains("3-12 questions"), "{lead}");
    assert!(lead.contains("≤3 at once, ≤8 total"), "{lead}");
    assert!(
        !lead.contains("save-passage") && !lead.contains("{{"),
        "{lead}"
    );
    let researcher = told(rows, "Research one question for the research lead.");
    assert!(!researcher.contains("acpc-delegate"), "{researcher}");
}

async fn over_mcp(mcp_http: bool) {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, mcp_http, !mcp_http);
    let look = |kind: &str| {
        vec![
            surface_request("initialize", &format!("{kind}_server")),
            surface_request("tools/list", &format!("{kind}_tools")),
        ]
    };
    let mut first = look("lead");
    first.extend([set_plan("open"), delegate(WORKER_QUESTION), finish()]);
    research_lead(
        &mut agent,
        vec![
            script(first),
            script(vec![
                call(
                    "publish_report",
                    json!({"title":"The tower","body":REPORT}),
                    "published",
                ),
                finish(),
            ]),
        ],
    );
    let mut work = look("researcher");
    work.extend([
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        refused_call(
            "set_plan",
            json!({"questions":[{"text":"x","state":"open"}]}),
            "refused",
        ),
        refused_call("delegate", json!({"tasks":[{"task":"more"}]}), "refused"),
        text("Paris [p1]."),
        finish(),
    ]);
    researcher(&mut agent, WORKER_QUESTION, vec![script(work)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_report(&completed);
    let rows = records(&world, "lead");
    assert_mcp_surface(&rows);
}

#[tokio::test]
async fn research_tools_are_offered_over_mcp_http() {
    over_mcp(true).await;
}

#[tokio::test]
async fn research_tools_are_offered_over_mcp_stdio() {
    over_mcp(false).await;
}

#[tokio::test]
async fn a_harness_with_only_a_shell_plans_saves_and_answers_with_the_report() {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, false, false);
    let plan = json!({"questions":[{"text":"Where is it?","state":"open"}]}).to_string();
    let passage = passage(PAGE, "It's in Paris; see \"map\" & more").to_string();
    research_lead(
        &mut agent,
        vec![
            script(vec![
                worker_command(&["set-plan", &plan], "plan"),
                worker_command(&["delegate", "--task", WORKER_QUESTION], "delegate"),
                finish(),
            ]),
            script(vec![
                text(format!("I have what I need.\n\n# The tower\n\n{REPORT}")),
                finish(),
            ]),
        ],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![script(vec![
            page_opened("open", PAGE, "It's in Paris; see \"map\" & more"),
            Step::Permission(PermissionStep {
                id: "save".into(),
                title: "save the passage".into(),
                command: Some(format!(
                    "acpc-worker save-passage '{}'",
                    passage.replace('\'', "'\\''")
                )),
                expect_outcome: Some("selected".into()),
                expect_option_id: Some(if cfg!(windows) { "deny" } else { "once" }.into()),
                ..PermissionStep::default()
            }),
            worker_command(&["save-passage", &passage], "saved"),
            text("Paris [p1]."),
            finish(),
        ])],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_report(&completed);
    let rows = records(&world, "lead");
    let saved = rows
        .iter()
        .find(|row| row["kind"] == "saved")
        .expect("saved passage");
    let saved: Value =
        serde_json::from_str(saved["stdout"].as_str().expect("stdout")).expect("json answer");
    assert_eq!(
        saved,
        json!({"id":"p1","origin":"tool_output","saved":1,"limit":60})
    );
    let lead = told(&rows, "Lead one research run and publish a cited report.");
    assert!(lead.contains("acpc-worker set-plan '"), "{lead}");
    assert!(lead.contains("You have no publish_report tool."), "{lead}");
    let researcher = told(&rows, "Research one question for the research lead.");
    assert!(
        researcher.contains("acpc-worker save-passage '"),
        "{researcher}"
    );
}

fn block(operation: &Value) -> Step {
    text(format!("```acpc-delegate\n{operation}\n```"))
}

#[tokio::test]
async fn a_harness_without_tools_can_save_as_many_passages_as_the_others() {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, false, false);
    let mut scripts: Vec<_> = (1..=20)
        .map(|number| {
            let mut save = passage(PAGE, &format!("Fact number {number}."));
            save["action"] = json!("save_passage");
            script(vec![block(&save), finish()])
        })
        .collect();
    scripts[0]
        .steps
        .insert(0, page_opened("open", PAGE, "Fact number 1."));
    scripts.push(script(vec![
        text(format!("# The tower\n\n{REPORT}")),
        finish(),
    ]));
    research_lead(&mut agent, scripts);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_report(&completed);
}

#[tokio::test]
async fn a_report_beside_an_operation_is_not_lost() {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, false, false);
    let mut save = passage(PAGE, FACT);
    save["action"] = json!("save_passage");
    let answered = json!({
        "action":"set_plan",
        "questions":[{"text":"Where is it?","state":"answered"}],
    });
    research_lead(
        &mut agent,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                block(&save),
                finish(),
            ]),
            script(vec![
                text(format!("# The tower\n\n{REPORT}\n\n")),
                block(&answered),
                finish(),
            ]),
            script(vec![text("The report is above."), finish()]),
        ],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_report(&completed);
}

#[tokio::test]
async fn a_harness_without_tools_uses_blocks_in_its_answers() {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, false, false);
    research_lead(
        &mut agent,
        vec![
            script(vec![
                block(&json!({"actions":[
                    {"action":"set_plan","questions":[{"text":"Where is it?","state":"open"}]},
                    {"action":"delegate","tasks":[{"task":WORKER_QUESTION}]},
                ]})),
                finish(),
            ]),
            script(vec![finish()]),
            script(vec![text(format!("# The tower\n\n{REPORT}")), finish()]),
        ],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                block(&json!({"actions":[
                    {"action":"save_passage","url":PAGE,"title":"The tower","excerpt":FACT},
                ]})),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "\"id\":\"p1\"".into(),
                },
                text("Paris [p1]."),
                finish(),
            ]),
        ],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_report(&completed);
    assert!(
        completed.stderr.contains("○ Where is it?"),
        "{}",
        completed.stderr
    );
}
