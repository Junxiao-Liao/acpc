use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{PromptScript, Scenario, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use serde_json::{Value, json};

const SLOW_DIRECTORIES: usize = 12;

fn write_project_file(world: &AcpcWorld, relative: &str) {
    let path = world.workspace.join("project").join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("project parent");
    }
    std::fs::write(path, "file search fixture\n").expect("project file");
}

fn seed(world: &AcpcWorld) -> anyhow::Result<()> {
    std::fs::create_dir_all(world.workspace.join("project"))?;
    for relative in [
        "core/src/alpha_story.rs",
        "core/src/alpha_rank.rs",
        "target/generated/alpha_target.rs",
        "ignored/alpha_ignored.rs",
    ] {
        write_project_file(world, relative);
    }
    std::fs::write(world.workspace.join("project/.gitignore"), "ignored/\n")?;
    std::fs::write(world.workspace.join("alpha_outside.rs"), "outside\n")?;
    #[cfg(unix)]
    {
        let outside = world.path("secret_outside.rs");
        std::fs::write(&outside, "secret\n")?;
        std::os::unix::fs::symlink(
            &outside,
            world.workspace.join("project").join("linked_secret.rs"),
        )?;
    }
    let mut fixture = Scenario::v1()
        .named("file-search-fixture")
        .session("file-search");
    fixture.log_file = Some(world.fixture_log.display().to_string());
    fixture.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("file search ready"), finish()],
    }];
    fixture.repeat_last_prompt = true;
    world.seed_fake_harness("fixture", &fixture);
    Ok(())
}

fn collect_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(rows) => {
            for row in rows {
                collect_strings(row, out);
            }
        }
        Value::Object(map) => {
            for row in map.values() {
                collect_strings(row, out);
            }
        }
        _ => {}
    }
}

fn response_strings(value: &Value) -> Vec<String> {
    let mut rows = Vec::new();
    collect_strings(value, &mut rows);
    rows
}

async fn answer(client: &HostClient, session: &str, query: &str) -> anyhow::Result<Value> {
    let response = client
        .get(&format!("/api/sessions/{session}/files?q={query}&limit=30"))
        .await?;
    assert_eq!(response.status, 200, "{response:?}");
    Ok(response.body)
}

async fn search(client: &HostClient, session: &str, query: &str) -> anyhow::Result<Vec<String>> {
    Ok(response_strings(&answer(client, session, query).await?))
}

async fn start(client: &HostClient) -> anyhow::Result<String> {
    let created = client
        .create_session(json!({"harness":"fixture","workspace":"project"}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    Ok(created.body["id"].as_str().expect("session id").to_owned())
}

#[tokio::test]
async fn host_file_search_is_fuzzy_ranked_and_workspace_confined() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world)?;
    let (mut host, client, _) = launch_host(&world, true).await?;
    let unauthenticated = HostClient::new(&client.base_url)?;
    let session = &start(&client).await?;
    assert_eq!(
        unauthenticated
            .get(&format!("/api/sessions/{session}/files?q=alpha"))
            .await?
            .status,
        401
    );
    assert_eq!(
        HostClient::new(&client.base_url)?
            .with_token(&"0".repeat(64))
            .get(&format!("/api/sessions/{session}/files?q=alpha"))
            .await?
            .status,
        401
    );
    let fuzzy = search(&client, session, "cst").await?;
    assert!(
        fuzzy.iter().any(|row| row == "core/src/alpha_story.rs"),
        "fuzzy file search missed core/src/alpha_story.rs: {fuzzy:?}"
    );
    let alpha = search(&client, session, "alpha").await?;
    for leading in ["/", "./"] {
        assert_eq!(
            search(&client, session, &format!("{leading}alpha")).await?,
            alpha
        );
    }
    for nowhere in ["../alpha", "C:", &"a".repeat(1025)] {
        assert_eq!(
            search(&client, session, nowhere).await?,
            Vec::<String>::new()
        );
    }
    for expected in [
        "core/src/alpha_rank.rs",
        "target/generated/alpha_target.rs",
        "ignored/alpha_ignored.rs",
    ] {
        assert!(
            alpha.iter().any(|row| row == expected),
            "file search missed {expected}: {alpha:?}"
        );
    }
    let normal = alpha
        .iter()
        .position(|row| row == "core/src/alpha_rank.rs")
        .expect("normal row");
    let target = alpha
        .iter()
        .position(|row| row == "target/generated/alpha_target.rs")
        .expect("target row");
    let ignored = alpha
        .iter()
        .position(|row| row == "ignored/alpha_ignored.rs")
        .expect("ignored row");
    assert!(
        normal < target && normal < ignored,
        "low-priority rows outranked normal rows: {alpha:?}"
    );
    assert!(
        !alpha.iter().any(|row| row.contains("alpha_outside.rs")),
        "file search escaped the session workspace: {alpha:?}"
    );
    #[cfg(unix)]
    {
        let secret = search(&client, session, "secret").await?;
        assert!(
            !secret
                .iter()
                .any(|row| row.contains("secret_outside") || row.contains("linked_secret")),
            "file search followed a symlink outside the workspace: {secret:?}"
        );
    }
    let missing = client
        .get("/api/sessions/00000000-0000-0000-0000-000000000000/files?q=alpha")
        .await?;
    assert_eq!(missing.status, 404, "{missing:?}");

    host.close_stdin();
    let stopped = host.wait_exit(10).await?;
    assert!(stopped.success(), "host exit failed: {}", stopped.stderr);
    world.assert_clean_fixture();
    Ok(())
}

fn write_directories_that_are_slow_to_scan(world: &AcpcWorld) -> anyhow::Result<()> {
    let ignore_rules: String = (0..4000)
        .map(|rule| format!("*{rule}*[a-z]?{rule}*\n"))
        .collect();
    for directory in 0..SLOW_DIRECTORIES {
        let directory = format!("slow/{directory}");
        write_project_file(world, &format!("{directory}/omega.rs"));
        let rules_file = world
            .workspace
            .join("project")
            .join(directory)
            .join(".gitignore");
        std::fs::write(rules_file, &ignore_rules)?;
    }
    Ok(())
}

#[tokio::test]
async fn a_slow_folder_answers_with_the_files_found_so_far() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed(&world)?;
    write_directories_that_are_slow_to_scan(&world)?;
    let (_host, client, _) = launch_host(&world, true).await?;
    let session = start(&client).await?;
    let early = answer(&client, &session, "alpha_story").await?;
    assert_eq!(early["scanning"], true, "{early}");
    assert_eq!(early["truncated"], true, "{early}");
    assert_eq!(early["files"][0]["path"], "core/src/alpha_story.rs");
    let all = loop {
        let found = answer(&client, &session, "omega").await?;
        if found["scanning"] == false {
            break found;
        }
    };
    assert_eq!(all["truncated"], false, "{all}");
    let files = all["files"].as_array().expect("found files");
    assert_eq!(files.len(), SLOW_DIRECTORIES, "{all}");
    Ok(())
}
