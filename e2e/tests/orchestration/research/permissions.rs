use super::support::*;

const NOT_PUBLIC: [&str; 14] = [
    "http://localhost:8080/admin",
    "http://tower.localhost/",
    "http://127.0.0.1/",
    "http://2130706433/",
    "http://10.1.2.3/",
    "http://192.168.1.1/",
    "http://169.254.169.254/latest/meta-data",
    "http://100.64.0.1/",
    "http://[::1]/",
    "http://[fd00::1]/",
    "http://[::ffff:10.0.0.1]/",
    "http://printer.local/",
    "http://vault.internal/",
    "file:///etc/passwd",
];

fn asks(id: &str, tool_call: Value, allowed: bool, reason: Option<&str>) -> Step {
    let option = if allowed { "once" } else { "deny" };
    let mut tool_call = tool_call;
    tool_call["toolCallId"] = json!(id);
    Step::Permission(PermissionStep {
        id: id.into(),
        tool_call: Some(tool_call),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(option.into()),
        expect_reason_contains: reason.map(str::to_owned),
        ..PermissionStep::default()
    })
}

fn fetch(url: &str) -> Value {
    json!({"title":"Fetch a page","kind":"fetch","rawInput":{"url":url,"prompt":"read it"}})
}

fn web_requests() -> Vec<Step> {
    let mut steps = vec![
        asks("page", fetch(PAGE), true, None),
        asks(
            "query",
            json!({"title":"Search","kind":"search","rawInput":{"query":"tower height"}}),
            true,
            None,
        ),
        asks(
            "grep",
            json!({"title":"Search files","kind":"search","rawInput":{"pattern":PAGE,"path":"/etc"}}),
            false,
            Some("outside the granted scope"),
        ),
        asks(
            "no-address",
            json!({"title":"Fetch","kind":"fetch","rawInput":{"url":"tower"}}),
            false,
            Some("public http and https addresses"),
        ),
        asks(
            "hidden",
            json!({"title":"Fetch","kind":"fetch","rawInput":{"url":PAGE,"proxy":"http://10.0.0.1/"}}),
            false,
            Some("public http and https addresses"),
        ),
    ];
    steps.extend(NOT_PUBLIC.iter().enumerate().map(|(number, url)| {
        asks(
            &format!("private-{number}"),
            fetch(url),
            false,
            Some("public http and https addresses"),
        )
    }));
    steps
}

#[tokio::test]
async fn allow_web_covers_public_pages_and_searches_only() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut steps = web_requests();
    steps.extend([
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ]);
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.success(), "{}", completed.stderr);
    assert!(
        completed
            .stderr
            .contains("read-only + web reading (--allow-web)"),
        "{}",
        completed.stderr
    );
}

#[tokio::test]
async fn ordinary_prompts_can_be_allowed_to_read_the_web_too() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut steps = web_requests();
    steps.extend([text("done"), finish()]);
    agent.prompts = vec![script(steps)];
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = world.prompt_extra("lead", QUESTION, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.success(), "{}", completed.stderr);
}

#[tokio::test]
async fn research_sessions_use_their_own_tools_but_change_no_files() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let no_edits = prompt_file("research/no_edits.md");
    let requests = |role: &str| {
        vec![
            asks(
                &format!("{role}-edit"),
                json!({"title":"Edit notes.md","kind":"edit","rawInput":{"path":"notes.md"}}),
                false,
                Some(no_edits.trim()),
            ),
            asks(
                &format!("{role}-save"),
                json!({"title":"mcp__acpc-subagents__save_passage","kind":"other","rawInput":passage(PAGE, FACT)}),
                true,
                None,
            ),
        ]
    };
    let mut lead = requests("lead");
    lead.extend([delegate(WORKER_QUESTION), finish()]);
    research_lead(
        &mut agent,
        vec![
            script(lead),
            script(vec![publish("It is 330 metres tall [p1]."), finish()]),
        ],
    );
    let mut work = requests("worker");
    work.extend([
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        text("330 metres [p1]."),
        finish(),
    ]);
    researcher(&mut agent, WORKER_QUESTION, vec![script(work)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web", "--allow-write"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.success(), "{}", completed.stderr);
}

#[tokio::test]
async fn denied_web_requests_end_the_run_with_the_name_of_the_flag() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        vec![script(vec![
            asks("page", fetch(PAGE), false, Some("--allow-web")),
            call(
                "publish_report",
                json!({"no_web_access":"The page was blocked."}),
                "published",
            ),
            finish(),
        ])],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &[]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert_eq!(completed.code, Some(1));
    assert!(completed.stdout.is_empty(), "{}", completed.stdout);
    for line in [
        "Error: The page was blocked.",
        "Add --allow-web to allow them.",
    ] {
        assert!(
            completed.stderr.contains(line),
            "{line}: {}",
            completed.stderr
        );
    }
    let events = events(&world, &completed).await;
    let end = parts(&events, "end")[0];
    assert_eq!(end["reason"], "no_web_access");
    assert_eq!(end["message"], "The page was blocked.");
    assert!(parts(&events, "report").is_empty());
}
