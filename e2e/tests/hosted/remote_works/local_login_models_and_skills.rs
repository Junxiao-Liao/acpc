use acpc_e2e::failure_details::ShownCommand;
use acpc_e2e::waiting::wait_until;
use std::path::Path;

use super::support::*;

fn login_may_end(world: &AcpcWorld) -> std::path::PathBuf {
    world.path("login-may-end")
}

pub fn seed_demo_harness(world: &AcpcWorld) -> anyhow::Result<()> {
    let mut scenario = Scenario::v2();
    scenario.controls.models = [
        ("model-alpha", "Alpha Fast"),
        ("model-beta", "Beta Deep"),
        ("model-orchestrator", "Orchestrator"),
    ]
    .into_iter()
    .map(|(id, name)| FakeModelSpec {
        id: id.into(),
        name: name.into(),
        description: None,
    })
    .collect();
    scenario.controls.current_model = "model-alpha".into();
    let login_script = world.path("login.sh");
    std::fs::write(
        &login_script,
        format!(
            "echo 'Key sk-0123456789abcdefghij, password=hunter2, task-force sk-shop'\n\
         echo 'Visit https://auth.example.invalid/desk-task-1?code=a1 and enter code: ABCD-1234'\n\
         echo 'Authorization: Bearer abc.def.ghi and \"access_token\": \"tok-1\" stay hidden'\n\
         while [ ! -e '{}' ]; do sleep 0.05; done\necho 'Authorized'\n",
            login_may_end(world).display()
        ),
    )?;
    let mut command = std::process::Command::new(resolve_acpc_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .args(["harness", "add", "demo"])
        .arg(resolve_fake_acp_bin())
        .arg("--env")
        .arg(format!("ACPC_FAKE_SCENARIO={}", scenario.to_json()))
        .arg("--env")
        .arg("SECRET_TOKEN=do-not-leak")
        .arg("--login-command")
        .arg("sh")
        .arg("--login-arg")
        .arg(login_script.display().to_string())
        .arg("--default");
    let output = command.shown_output()?;
    ensure!(
        output.status.success(),
        "harness add demo failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

pub async fn launch_local_host(
    world: &AcpcWorld,
    token: &str,
    skills: &Path,
) -> anyhow::Result<LocalHost> {
    let mut command = tokio::process::Command::new(resolve_acpc_host_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .arg("--workspace-root")
        .arg(&world.workspace)
        .arg("--skills-dir")
        .arg(skills)
        .args(["--port", "0"]);
    let mut process = CliSession::spawn_command(command)?;
    process.send_line(token).await?;
    process.wait_stdout("\n", 1, 10).await?;
    let stdout = process.stdout_so_far();
    let listener = stdout
        .lines()
        .find_map(|line| line.strip_prefix("Listening: http://"))
        .with_context(|| {
            format!(
                "local host did not print readiness; stderr: {}",
                process.stderr_so_far()
            )
        })?;
    ensure!(
        listener.starts_with("127.0.0.1:"),
        "invalid local listener {listener:?}"
    );
    Ok(LocalHost {
        _process: process,
        base: format!("http://{listener}"),
        client: reqwest::Client::builder().no_proxy().build()?,
    })
}

async fn assert_login_succeeds_without_leaking(
    host: &LocalHost,
    token: &str,
    login_may_end: &Path,
) -> anyhow::Result<()> {
    let client = &host.client;
    let base = &host.base;
    let (status, login_start) = api_json(
        client,
        base,
        Method::POST,
        "/api/harnesses/demo/login",
        token,
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{login_start}");
    let attempt_id = login_start["attempt_id"]
        .as_str()
        .context("missing login attempt id")?;
    let masked = json!("Authorization: Bearer *** and \"access_token\": \"***\" stay hidden");
    wait_until("the end of the sign-in", async || {
        let (status, polled) = api_json(
            client,
            base,
            Method::GET,
            &format!("/api/harnesses/demo/login/{attempt_id}"),
            token,
            None,
        )
        .await?;
        assert_eq!(status, StatusCode::OK, "{polled}");
        assert!(
            !serde_json::to_string(&polled)?.contains("do-not-leak"),
            "secret env value leaked into login status: {polled}"
        );
        if polled["status"]["state"] == "awaiting_user" {
            assert_eq!(
                polled["status"]["url"],
                "https://auth.example.invalid/desk-task-1?code=a1"
            );
            assert_eq!(polled["status"]["code"], "ABCD-1234");
            if polled["status"]["message"] == masked {
                std::fs::write(login_may_end, "now")?;
            }
        }
        ensure!(polled["status"]["state"] == "succeeded", "{polled}");
        Ok(())
    })
    .await
}

async fn assert_model_search_and_switch(
    host: &LocalHost,
    token: &str,
    sid: &str,
) -> anyhow::Result<()> {
    let client = &host.client;
    let base = &host.base;
    let (status, empty_search) = api_json(
        client,
        base,
        Method::GET,
        &format!("/api/sessions/{sid}/models?q="),
        token,
        None,
    )
    .await?;
    assert!(
        status == StatusCode::OK
            && empty_search["matches"]
                .as_array()
                .is_some_and(|m| m.len() == 3)
            && empty_search["total_available"] == 3,
        "{empty_search}"
    );

    let (status, found) = api_json(
        client,
        base,
        Method::GET,
        &format!("/api/sessions/{sid}/models?q=beta"),
        token,
        None,
    )
    .await?;
    assert!(
        status == StatusCode::OK
            && found["matches"].as_array().is_some_and(|m| m.len() == 1)
            && found["matches"][0]["id"] == "model-beta",
        "{found}"
    );

    let (status, switched) = api_json(
        client,
        base,
        Method::POST,
        &format!("/api/sessions/{sid}/model"),
        token,
        Some(&json!({"model_id":"model-beta"})),
    )
    .await?;
    assert!(
        status == StatusCode::OK && switched["model_id"] == "model-beta",
        "{status} {switched}"
    );
    Ok(())
}

pub async fn verify_local_login_models_and_skills() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_demo_harness(&world)?;
    let token = "a".repeat(64);
    let host = launch_local_host(&world, &token, &workspace_root().join("skills")).await?;
    let client = &host.client;
    let base = &host.base;

    let (status, skills) = api_json(client, base, Method::GET, "/api/skills", &token, None).await?;
    assert_eq!(status, StatusCode::OK, "{skills}");
    let names: Vec<&str> = skills
        .as_array()
        .context("skills was not an array")?
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(
        names.contains(&"visualization") && names.contains(&"office-docs"),
        "{names:?}"
    );

    assert_login_succeeds_without_leaking(&host, &token, &login_may_end(&world)).await?;
    let (status, created) = api_json(
        client,
        base,
        Method::POST,
        "/api/sessions",
        &token,
        Some(&json!({"harness":"demo","workspace":"."})),
    )
    .await?;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let sid = created["id"].as_str().context("missing session id")?;

    assert_model_search_and_switch(&host, &token, sid).await?;
    Ok(())
}

#[tokio::test]
async fn local_login_models_and_skills() -> anyhow::Result<()> {
    timeout(CASE_ONE_BUDGET, verify_local_login_models_and_skills()).await??;
    Ok(())
}

fn write_skill(folder: &Path, content: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join("SKILL.md"), content)
}

#[tokio::test]
async fn every_skill_of_the_folder_is_listed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let skills = world.path("skills");
    for number in 0..70 {
        let content = format!("---\nname: skill-{number:02}\ndescription: Number {number}\n---\n");
        write_skill(&skills.join(format!("folder-{number:02}")), &content)?;
    }
    let block =
        "---\nname: large\ndescription: >-\n  Reads a page\n  and answers.\nother: x\n---\n";
    write_skill(
        &skills.join("large"),
        &(block.to_owned() + &"text ".repeat(40_000)),
    )?;
    write_skill(
        &skills.join("plain"),
        &format!("# Title\n\n{}\n", "word ".repeat(60)),
    )?;
    let mut named = vec![("large", "Reads a page and answers.".to_owned())];
    {
        let elsewhere = world.path("dotfiles/linked");
        write_skill(&elsewhere, "---\ndescription: \"From my dotfiles\"\n---\n")?;
        std::os::unix::fs::symlink(&elsewhere, skills.join("linked"))?;
        std::os::unix::fs::symlink("nowhere", skills.join("large/again"))?;
        std::fs::create_dir(skills.join("lost"))?;
        std::os::unix::fs::symlink("nowhere", skills.join("lost/SKILL.md"))?;
        named.push(("linked", "From my dotfiles".to_owned()));
        named.push(("lost", "Skill pack".to_owned()));
    }
    named.push(("plain", "word ".repeat(32).trim_end().to_owned() + "…"));
    let numbered = (0..70).map(|number| (format!("skill-{number:02}"), format!("Number {number}")));
    let wanted: Vec<_> = named
        .into_iter()
        .map(|(name, description)| (name.to_owned(), description))
        .chain(numbered)
        .collect();
    let token = "a".repeat(64);
    let host = launch_local_host(&world, &token, &skills).await?;
    let (status, listed) = api_json(
        &host.client,
        &host.base,
        Method::GET,
        "/api/skills",
        &token,
        None,
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    let found: Vec<_> = listed
        .as_array()
        .into_iter()
        .flatten()
        .map(|skill| {
            let text = |key: &str| skill[key].as_str().unwrap_or_default().to_owned();
            (text("name"), text("description"))
        })
        .collect();
    assert_eq!(found, wanted);
    Ok(())
}
