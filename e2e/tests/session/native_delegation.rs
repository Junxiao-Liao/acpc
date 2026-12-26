use std::path::{Path, PathBuf};

use acpc_e2e::acpc_world::{AcpcWorld, Completed, run_capture};
use acpc_e2e::fake_acp_spec::{AttachScript, PromptScript, Scenario, finish, text};
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::orchestration_support::read_jsonl;
use anyhow::Context;
use serde_json::{Value, json};

const INSTRUCTION: &str = "Do not use built-in subagent";

fn scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.record_prompts = true;
    scenario.record_session_params = true;
    scenario.repeat_last_prompt = true;
    scenario.capabilities.no_native_delegation_switch = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("answer"), finish()],
    }];
    scenario
}

fn harness_named(world: &AcpcWorld, name: &str) -> anyhow::Result<PathBuf> {
    let source = acpc_e2e::resolve_fake_acp_bin();
    let directory = world.path("bin");
    std::fs::create_dir_all(&directory)?;
    let mut target = directory.join(name);
    if let Some(extension) = source.extension() {
        target.set_extension(extension);
    }
    std::fs::copy(source, &target)?;
    Ok(target)
}

fn seed(
    world: &AcpcWorld,
    command: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    scenario: &Scenario,
) -> anyhow::Result<()> {
    let file = world.path("scenario.json");
    std::fs::write(&file, scenario.to_json())?;
    let file = file.display().to_string();
    let env: Vec<(String, String)> = env
        .iter()
        .copied()
        .chain([("ACPC_FAKE_SCENARIO_FILE", file.as_str())])
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    acpc_e2e::seed_harness(&world.data_dir, "agent", command, &args, &env, true)
}

async fn ask(world: &AcpcWorld) -> anyhow::Result<Completed> {
    let temporary = world.path("tmp");
    std::fs::create_dir_all(&temporary)?;
    let mut command = world.command();
    command
        .args(["--harness", "agent", "--prompt", "hello"])
        .current_dir(&world.workspace)
        .env("HOME", world.root.path())
        .env("USERPROFILE", world.root.path())
        .env("XDG_CONFIG_HOME", world.path("xdg"))
        .envs(acpc_e2e::temporary_folder_variables(&temporary));
    Ok(run_capture(&mut command, 15).await)
}

fn records(world: &AcpcWorld, kind: &str) -> Vec<Value> {
    read_jsonl(&world.path("records.jsonl"))
        .into_iter()
        .filter(|row| row["kind"] == kind)
        .collect()
}

async fn launched(
    command: &str,
    args: &[&str],
    env: &[(&str, &str)],
    recorded: &[&str],
) -> anyhow::Result<(AcpcWorld, Value)> {
    let world = AcpcWorld::new();
    let mut scenario = scenario(&world);
    scenario.record_launch_env = Some(recorded.iter().map(|name| (*name).to_owned()).collect());
    let program = harness_named(&world, command)?;
    seed(&world, &program, args, env, &scenario)?;
    let run = ask(&world).await?;
    assert!(run.success(), "{command} did not answer: {run:?}");
    let launch = records(&world, "launch")
        .pop()
        .context("the harness launch was not recorded")?;
    Ok((world, launch))
}

fn was_instructed(world: &AcpcWorld) -> bool {
    records(world, "prompt").iter().any(|row| {
        row["text"]
            .as_str()
            .is_some_and(|text| text.contains(INSTRUCTION))
    })
}

fn environment_document(launch: &Value, name: &str) -> anyhow::Result<Value> {
    let text = launch["env"][name]
        .as_str()
        .with_context(|| format!("{name} was not set: {launch}"))?;
    Ok(serde_json::from_str(text)?)
}

#[tokio::test]
async fn unknown_harness_is_asked_once_and_history_keeps_only_the_user_text() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let mut scenario = scenario(&world);
    scenario.prompts = ["one done", "two done"]
        .map(|answer| PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![text(answer), finish()],
        })
        .to_vec();
    seed(
        &world,
        &acpc_e2e::resolve_fake_acp_bin(),
        &[],
        &[],
        &scenario,
    )?;
    let mut command = world.command();
    command
        .args(["--plain", "--harness", "agent"])
        .current_dir(&world.workspace);
    let mut run = InteractiveRun::spawn(command)?;
    run.write_line("first").await?;
    run.wait_stdout_text("one done", 10).await?;
    run.write_line("second").await?;
    run.wait_stdout_text("two done", 10).await?;
    run.close_stdin();
    run.wait_exit(10).await?;
    let prompts = records(&world, "prompt");
    let texts: Vec<&str> = prompts
        .iter()
        .filter_map(|row| row["text"].as_str())
        .collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[0].starts_with("first"), "{texts:?}");
    assert!(texts[0].contains(INSTRUCTION), "{texts:?}");
    assert_eq!(texts[1], "second");
    let session = acpc_e2e::session_id_from_stderr(&run.stderr_text()).context("session id")?;
    let history = serde_json::to_string(&world.replay_events(&session, None).await)?;
    assert!(history.contains("first"), "{history}");
    assert!(!history.contains(INSTRUCTION), "{history}");
    Ok(())
}

#[tokio::test]
async fn system_prompt_carries_the_instruction_where_supported() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = scenario(&world);
    scenario.capabilities.system_prompt = true;
    seed(
        &world,
        &acpc_e2e::resolve_fake_acp_bin(),
        &[],
        &[],
        &scenario,
    )?;
    let run = ask(&world).await?;
    assert!(run.success(), "{run:?}");
    let created = records(&world, "session_new");
    assert!(
        created[0]["system_text"]
            .as_str()
            .is_some_and(|text| text.contains(INSTRUCTION)),
        "{created:?}"
    );
    assert!(!was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn harness_that_offers_a_switch_gets_it_for_new_and_resumed_sessions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = scenario(&world);
    scenario.capabilities.no_native_delegation_switch = false;
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    seed(
        &world,
        &acpc_e2e::resolve_fake_acp_bin(),
        &[],
        &[],
        &scenario,
    )?;
    let run = ask(&world).await?;
    let session = run.session_id().context("session id")?;
    let resumed = world
        .run(&["--resume", &session, "--prompt", "again"], 15)
        .await;
    assert!(resumed.success(), "{resumed:?}");
    let off = json!({"acpc/nativeDelegation": false});
    for kind in ["session_new", "session_attach"] {
        let requests = records(&world, kind);
        assert_eq!(requests.len(), 1, "{kind}: {requests:?}");
        assert_eq!(requests[0]["meta"], off, "{kind}");
    }
    assert!(!was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn known_harnesses_start_with_their_own_switch() -> anyhow::Result<()> {
    let (world, grok) = launched(
        "grok",
        &["agent", "stdio"],
        &[],
        &["GROK_SUBAGENTS", "GROK_WORKFLOWS"],
    )
    .await?;
    assert_eq!(
        grok["env"],
        json!({"GROK_SUBAGENTS": "0", "GROK_WORKFLOWS": "0"})
    );
    assert!(!was_instructed(&world));

    let (world, _) = launched("claude-agent-acp", &[], &[], &[]).await?;
    assert_eq!(
        records(&world, "session_new")[0]["meta"],
        json!({"claudeCode": {"options": {"disallowedTools": ["Agent", "Task", "Workflow"]}}})
    );

    let (_, codex) = launched(
        "npx",
        &["-y", "@zed-industries/codex-acp@0.16.0"],
        &[],
        &["CODEX_CONFIG"],
    )
    .await?;
    let args = codex["args"].to_string();
    assert!(args.contains("features.multi_agent=false"), "{args}");
    assert_eq!(codex["env"]["CODEX_CONFIG"], Value::Null);

    let (world, gemini) = launched("gemini", &["--acp"], &[], &[]).await?;
    assert_eq!(gemini["args"][0], "--acp");
    assert_eq!(gemini["args"][1], "--admin-policy");
    let policy = gemini["files"].to_string();
    assert!(policy.contains("invoke_agent"), "{policy}");
    assert!(!was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn switch_is_added_to_what_the_user_already_configured() -> anyhow::Result<()> {
    let (_, codex) = launched(
        "npx",
        &["-y", "@agentclientprotocol/codex-acp@2.18.0"],
        &[(
            "CODEX_CONFIG",
            r#"{"model":"mine","features":{"web_search":true}}"#,
        )],
        &["CODEX_CONFIG"],
    )
    .await?;
    assert_eq!(
        environment_document(&codex, "CODEX_CONFIG")?,
        json!({
            "model": "mine",
            "agents": {"enabled": false},
            "features": {"web_search": true, "multi_agent": false, "multi_agent_v2": false}
        })
    );
    let (_, copilot) = launched(
        "copilot",
        &["--acp", "--excluded-tools=shell,task"],
        &[],
        &[],
    )
    .await?;
    assert_eq!(
        copilot["args"],
        json!([
            "--acp",
            "--excluded-tools=shell,task,read_agent,write_agent,list_agents"
        ])
    );
    let (_, kimi) = launched(
        "kimi",
        &["acp"],
        &[("KIMI_CODE_TOOLS_DISABLED", "Shell")],
        &["KIMI_CODE_TOOLS_DISABLED"],
    )
    .await?;
    assert_eq!(
        kimi["env"]["KIMI_CODE_TOOLS_DISABLED"],
        "Shell,Agent,AgentSwarm"
    );
    let (world, unreadable) = launched(
        "opencode",
        &["acp"],
        &[("OPENCODE_CONFIG_CONTENT", "not a document")],
        &["OPENCODE_CONFIG_CONTENT"],
    )
    .await?;
    assert_eq!(
        unreadable["env"]["OPENCODE_CONFIG_CONTENT"],
        "not a document"
    );
    assert!(was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn private_config_copy_keeps_user_settings_and_is_removed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let original = "// mine\n{\"model\": \"fast\", \"subagents_enabled\": true,}\n";
    let config = world.path(".config/devin/config.json");
    std::fs::create_dir_all(config.parent().context("config directory")?)?;
    std::fs::write(&config, original)?;
    let mut scenario = scenario(&world);
    scenario.record_launch_env = Some(Vec::new());
    let program = harness_named(&world, "devin")?;
    let home = world.root.path().display().to_string();
    let env: &[(&str, &str)] = if cfg!(windows) {
        &[("HOME", &home)]
    } else {
        &[]
    };
    seed(&world, &program, &["acp"], env, &scenario)?;
    let run = ask(&world).await?;
    assert!(run.success(), "{run:?}");
    let launch = records(&world, "launch").pop().context("launch")?;
    assert_eq!(launch["args"][0], "--config");
    assert_eq!(launch["args"][2], "acp");
    let copy = launch["args"][1].as_str().context("copied file")?;
    let copied: Value =
        serde_json::from_str(launch["files"][copy].as_str().context("copied content")?)?;
    assert_eq!(copied, json!({"model": "fast", "subagents_enabled": false}));
    assert_eq!(std::fs::read_to_string(&config)?, original);
    assert!(!Path::new(copy).exists(), "{copy} was left behind");
    assert!(!was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn harness_that_refuses_the_switch_still_starts_and_is_asked() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = scenario(&world);
    scenario.record_launch_env = Some(Vec::new());
    scenario.refuse_argument = Some("--exclude-tools".into());
    let program = harness_named(&world, "qwen")?;
    seed(&world, &program, &["--acp"], &[], &scenario)?;
    let run = ask(&world).await?;
    assert!(run.success(), "{run:?}");
    let launches = records(&world, "launch");
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(launches[0]["args"], json!(["--acp"]));
    assert!(was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn a_rule_for_every_tool_is_not_replaced_by_the_switch() -> anyhow::Result<()> {
    let permissions = r#"{"permission":"ask"}"#;
    let (world, opencode) = launched(
        "opencode",
        &["acp"],
        &[("OPENCODE_CONFIG_CONTENT", permissions)],
        &["OPENCODE_CONFIG_CONTENT"],
    )
    .await?;
    assert_eq!(opencode["env"]["OPENCODE_CONFIG_CONTENT"], permissions);
    assert!(was_instructed(&world));
    Ok(())
}

#[tokio::test]
async fn private_config_copy_follows_the_home_of_the_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let second_home = world.path("second-account");
    for (home, model) in [(world.root.path(), "first"), (&second_home, "second")] {
        let directory = home.join(".config/devin");
        std::fs::create_dir_all(&directory)?;
        std::fs::write(
            directory.join("config.json"),
            json!({"model": model}).to_string(),
        )?;
    }
    let mut scenario = scenario(&world);
    scenario.record_launch_env = Some(Vec::new());
    let program = harness_named(&world, "devin")?;
    let home = second_home.display().to_string();
    seed(&world, &program, &["acp"], &[("HOME", &home)], &scenario)?;
    let run = ask(&world).await?;
    assert!(run.success(), "{run:?}");
    let launch = records(&world, "launch").pop().context("launch")?;
    let copy = launch["args"][1].as_str().context("copied file")?;
    let copied: Value =
        serde_json::from_str(launch["files"][copy].as_str().context("copied content")?)?;
    assert_eq!(
        copied,
        json!({"model": "second", "subagents_enabled": false})
    );
    Ok(())
}
