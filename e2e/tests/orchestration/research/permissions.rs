use acpc_e2e::orchestration_support::research::*;

const NOT_PUBLIC: [&str; 18] = [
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
    "http://nas.home.arpa/",
    "http://router.lan/",
    "http://wiki.corp/",
    "https://example.com\t.vault.internal/",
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

fn kinds_of_web_requests() -> Vec<Step> {
    let outside = Some("outside the granted scope");
    let not_public = Some("public http and https addresses");
    let requests = [
        (fetch(PAGE), None),
        (
            json!({"title":format!("Fetch {PAGE}"),"kind":"fetch"}),
            None,
        ),
        (
            json!({"title":"Search","kind":"search","rawInput":{"query":"tower height","limit":5}}),
            None,
        ),
        (
            json!({
                "name":"WebSearch",
                "title":"Search \"tower height\"",
                "kind":"fetch",
                "rawInput":{"query":"tower height","allowed_domains":["example.com"]},
            }),
            None,
        ),
        (
            json!({"title":"Search files","kind":"search","rawInput":{"pattern":PAGE,"path":"/etc"}}),
            outside,
        ),
        (
            json!({"title":"Search files","kind":"search","rawInput":{"regex":PAGE,"dir":"/etc"}}),
            outside,
        ),
        (
            json!({"title":"Search files","kind":"search","rawInput":{"query":"tower","folder":"/etc"}}),
            outside,
        ),
        (
            json!({"title":"Send","kind":"fetch","rawInput":{"url":PAGE,"method":"POST","body":"x"}}),
            outside,
        ),
        (fetch("tower"), not_public),
        (
            json!({"title":"Fetch","kind":"fetch","rawInput":{"url":PAGE,"proxy":"http://10.0.0.1/"}}),
            not_public,
        ),
        (
            json!({"title":"Fetch https://vault.inter...","kind":"fetch"}),
            not_public,
        ),
    ];
    requests
        .into_iter()
        .enumerate()
        .map(|(number, (request, refused))| {
            asks(
                &format!("web-{number}"),
                request,
                refused.is_none(),
                refused,
            )
        })
        .collect()
}

fn requests_for_private_addresses() -> Vec<Step> {
    NOT_PUBLIC
        .iter()
        .enumerate()
        .map(|(number, url)| {
            asks(
                &format!("private-{number}"),
                fetch(url),
                false,
                Some("public http and https addresses"),
            )
        })
        .collect()
}

#[tokio::test]
async fn allow_web_covers_public_pages_and_searches_only() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut steps = kinds_of_web_requests();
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
            .contains("Allowed: reading, reading the web\n"),
        "{}",
        completed.stderr
    );
}

#[tokio::test]
async fn ordinary_prompts_can_be_allowed_to_read_the_web_too() {
    for mut steps in [kinds_of_web_requests(), requests_for_private_addresses()] {
        let world = AcpcWorld::new();
        let mut agent = harness(&world, "lead");
        steps.extend([text("done"), finish()]);
        agent.prompts = vec![script(steps)];
        world.seed_fake_harness_as("lead", &agent, true);

        let completed = world.prompt_extra("lead", QUESTION, &["--allow-web"]).await;

        assert_logs_clean(&[role_paths(&world, "lead").0]);
        assert!(completed.success(), "{}", completed.stderr);
    }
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
            asks(&format!("{role}-page"), fetch(PAGE), true, None),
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

fn announced(id: &str, status: &str, tool_call: &Value) -> Step {
    let mut update = tool_call.clone();
    update["sessionUpdate"] = json!("tool_call");
    update["toolCallId"] = json!(id);
    update["status"] = json!(status);
    Step::Update { update }
}

#[tokio::test]
async fn a_request_that_names_only_its_tool_call_is_judged_by_its_announcement() {
    let outside = Some("outside the granted scope");
    let no_edits = prompt_file("research/no_edits.md");
    let page =
        |url: &str| json!({"title":format!("Fetched {url}"),"kind":"fetch","rawInput":{"url":url}});
    let own_tool = json!({
        "title":"Calling save_passage from acpc-subagents",
        "rawInput":passage(PAGE, FACT),
    });
    let edit = json!({"title":"Edit notes.md","kind":"edit","rawInput":{"path":"notes.md"}});
    let named_like_own_tool = json!({
        "title":"make deploy # acpc-subagents",
        "kind":"execute",
        "rawInput":{"command":"make deploy # acpc-subagents"},
    });
    let cases = [
        ("page", "in_progress", page(PAGE), None),
        (
            "private",
            "pending",
            page("http://10.1.2.3/"),
            Some("public http and https addresses"),
        ),
        ("own", "pending", own_tool, None),
        ("edit", "pending", edit, Some(no_edits.trim())),
        (
            "command",
            "pending",
            named_like_own_tool,
            Some("not allowlisted by --allow-exec"),
        ),
        ("over", "failed", page(PAGE), outside),
    ];
    let mut steps: Vec<Step> = cases
        .iter()
        .flat_map(|(id, status, tool_call, refused)| {
            [
                announced(id, status, tool_call),
                asks(id, json!({}), refused.is_none(), *refused),
            ]
        })
        .collect();
    steps.extend([
        asks("unknown", json!({}), false, outside),
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ]);
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.success(), "{}", completed.stderr);
    assert!(
        completed
            .stderr
            .contains("Denied: Fetched http://10.1.2.3/\n"),
        "{}",
        completed.stderr
    );
}

#[tokio::test]
async fn an_agent_that_checks_citations_uses_no_tool() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        vec![script(vec![
            page_opened("open", PAGE, FACT),
            save(PAGE, FACT),
            publish("It is 330 metres tall [p1]."),
            finish(),
        ])],
    );
    let no_tools = prompt_file("research/no_tools.md");
    let run = json!({"title":"Run a command","kind":"execute","rawInput":{"command":"ls"}});
    let answer = vec![
        asks("page", fetch(PAGE), false, Some(no_tools.trim())),
        asks("run", run, false, Some(no_tools.trim())),
        Step::Elicit(ElicitStep {
            id: "form".into(),
            mode: "form".into(),
            message: "Allow the tool delegate of acpc-subagents?".into(),
            requested_schema: Some(json!({
                "type":"object",
                "properties":{"allow":{"type":"boolean"}},
                "required":["allow"],
            })),
            expect_action: Some("decline".into()),
            ..ElicitStep::default()
        }),
        text("1 yes"),
        finish(),
    ];
    agent.prompts = vec![script(answer)];
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--dangerously-allow-all"]).await;

    assert_logs_clean(&[role_paths(&world, "lead").0]);
    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stdout.contains("It is 330 metres tall [1].\n"));
    let checker = records(&world, "lead")
        .into_iter()
        .filter(|row| row["kind"] == "session_new")
        .find(|row| {
            row["system_text"]
                .as_str()
                .is_some_and(|text| text.starts_with("Check citations only:"))
        })
        .expect("session of the checker");
    assert_eq!(checker["mcp_servers"], json!([]), "{checker}");
    let told = checker["system_text"].as_str().expect("system prompt");
    assert_eq!(
        told.trim(),
        prompt_file("research/checker.md").trim(),
        "{told}"
    );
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

#[tokio::test]
async fn a_run_stopped_by_too_many_denied_web_requests_names_the_flag_too() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut steps: Vec<Step> = (1..=20)
        .map(|number| asks(&format!("page-{number}"), fetch(PAGE), false, None))
        .collect();
    steps.extend([Step::WaitCancel, finish()]);
    research_lead(&mut agent, vec![script(steps)]);
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &[]).await;

    assert_eq!(completed.code, Some(1));
    for line in [
        "Stopped after 20 denied requests",
        "Error: Research stopped",
        "Add --allow-web to allow them.",
    ] {
        assert!(
            completed.stderr.contains(line),
            "{line}: {}",
            completed.stderr
        );
    }
}
