
use std::collections::BTreeMap;
use std::path::Path;

use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
use acpc_e2e::fake_acp_spec::{
    FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, finish, text,
};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use serde_json::json;
use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, StaticHttpServer, TAB, UP, add_harness_command, assert_screen,
    assert_screen_absent, close_overlay_with_esc, create_tar_gz, exit_tui, settle, sha256_hex,
    wait_screen, wait_screen_clear,
};

const COMPOSER: &str = "Type a message · / commands · @ files";
const TOPOLOGY: &str = "Topology & Delegation";

fn effort_options(values: &[&str]) -> Vec<FakeOptionSpec> {
    values
        .iter()
        .map(|value| FakeOptionSpec {
            value: (*value).into(),
            name: format!("{}{}", value[..1].to_uppercase(), &value[1..]),
            description: None,
            group: None,
        })
        .collect()
}

fn mock_controls() -> FakeControlSpec {
    let mut model_effort_options = BTreeMap::new();
    model_effort_options.insert(
        "model-alpha".to_owned(),
        effort_options(&["low", "medium", "high"]),
    );
    model_effort_options.insert(
        "model-beta".to_owned(),
        effort_options(&["low", "medium", "high", "xhigh"]),
    );
    model_effort_options.insert("model-orchestrator".to_owned(), Vec::new());
    FakeControlSpec {
        models: vec![
            FakeModelSpec {
                id: "model-alpha".into(),
                name: "Alpha Fast".into(),
                description: None,
            },
            FakeModelSpec {
                id: "model-beta".into(),
                name: "Beta Deep".into(),
                description: None,
            },
            FakeModelSpec {
                id: "model-orchestrator".into(),
                name: "Orchestrator".into(),
                description: None,
            },
        ],
        effort_options: effort_options(&["low", "medium", "high"]),
        model_effort_options,
        current_model: "model-alpha".into(),
        current_effort: "medium".into(),
        ..FakeControlSpec::default()
    }
}

fn pty_mock_scenario(log_file: &Path) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(log_file.display().to_string());
    scenario.controls = mock_controls();
    scenario
}

fn spawn_tui(world: &AcpcWorld, env: &[(String, String)]) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        env,
        &world.workspace,
        110,
        32,
    )
}

fn executable_script(path: &Path, body: &str) -> anyhow::Result<()> {
    std::fs::write(path, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[tokio::test]
async fn first_run_onboarding() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mock = world.workspace.join("mock-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &mock)?;
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(&world, &[("ACPC_FAKE_SCENARIO".into(), scenario_json)])?;

    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen(&pty, "Connect a Harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen_absent(&pty, "Quick Start");
    assert_screen_absent(&pty, "1 Harnesses");
    assert_screen_absent(&pty, "2 Tiers");
    assert_screen_absent(&pty, "3 Models");
    assert_screen(&pty, "ACP Registry");
    assert_screen(&pty, "Configured");

    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    assert_screen(&pty, "Save");
    assert_screen(&pty, "Cancel");

    pty.write_str(&mock.display().to_string())?;
    settle(300).await;
    for _ in 0..5 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["Saving"], 10).await?;
    wait_screen(&pty, "model:default", 8).await?;

    pty.write(DOWN)?;
    settle(150).await;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    settle(1200).await;

    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, "mock-acp", 4).await?;
    assert_screen(&pty, "Harness   mock-acp (default)");

    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "first-run connect flow exited with {:?}",
        outcome.status
    );
    let out = acpc_e2e::tui_support::plain_text(&outcome.output);
    assert!(
        !out.contains("Quick Start"),
        "legacy quick start text in output"
    );
    Ok(())
}

#[tokio::test]
async fn bare_command_autodetect() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    let fake = acpc_e2e::resolve_fake_acp_bin();
    executable_script(
        &bin_dir.join("mock-subcmd"),
        &format!(
            "#!/bin/sh\nif [ \"$1\" = \"acp\" ]; then\n  exec \"{}\"\nfi\nexit 1\n",
            fake.display()
        ),
    )?;
    executable_script(
        &bin_dir.join("mock-bare"),
        &format!(
            "#!/bin/sh\nif [ \"$#\" -eq 0 ]; then\n  exec \"{}\"\nfi\nexit 1\n",
            fake.display()
        ),
    )?;

    let inherited_path = std::env::var("PATH").unwrap_or_default();
    let merged_path = format!("{}:{inherited_path}", bin_dir.display());
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(
        &world,
        &[
            ("PATH".into(), merged_path.clone()),
            ("ACPC_FAKE_SCENARIO".into(), scenario_json),
        ],
    )?;

    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    settle(400).await;
    add_harness_command(&pty, "mock-subcmd", "mock-subcmd").await?;
    for _ in 0..6 {
        pty.write(UP)?;
        settle(80).await;
    }
    add_harness_command(&pty, "mock-bare", "mock-bare").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "autodetect TUI exited with {:?}",
        outcome.status
    );

    let mut list_command = world.command();
    list_command
        .arg("harness")
        .arg("list")
        .env("PATH", &merged_path);
    let listed = run_capture(&mut list_command, 15).await;
    assert!(listed.success(), "harness list failed: {}", listed.stderr);
    assert!(
        listed.stdout.contains("mock-subcmd\tmock-subcmd acp")
            || listed
                .stdout
                .contains("mock-subcmd (default)\tmock-subcmd acp"),
        "missing auto-detected harness args: {}",
        listed.stdout
    );
    let bare_line = "mock-bare\tmock-bare";
    assert!(
        listed.stdout.contains(format!("{bare_line}\n").as_str())
            || listed.stdout.contains(format!("{bare_line}\t\n").as_str())
            || listed.stdout.lines().any(|line| line == bare_line),
        "missing bare fallback harness: {}",
        listed.stdout
    );
    Ok(())
}

fn registry_payload() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": "1.0.0",
        "agents": [
            {
                "id": "local-agent",
                "name": "Local Mock ACP",
                "version": "0.1.0",
                "description": "Local PATH binary agent",
                "distribution": {
                    "binary": {
                        "linux-x86_64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                        "darwin-aarch64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                    }
                },
            },
            {
                "id": "npx-agent",
                "name": "NPX Mock ACP",
                "version": "0.2.0",
                "description": "NPX runner agent",
                "distribution": {
                    "npx": {"package": "@example/mock-npx-acp@0.2.0", "args": ["--acp"]}
                },
            },
            {
                "id": "missing-agent",
                "name": "Missing Binary Agent",
                "version": "0.3.0",
                "description": "Binary not on PATH",
                "website": "https://example.invalid/missing",
                "distribution": {
                    "binary": {
                        "linux-x86_64": {"cmd": "./nonexistent-acp-bin", "args": ["acp"]}
                    }
                },
            },
        ],
    }))
    .expect("registry payload json")
}

#[tokio::test]
async fn registry_sync_consent_and_probe() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    executable_script(&bin_dir.join("mock-local-acp"), "#!/bin/sh\nexit 0\n")?;

    let server =
        StaticHttpServer::start(vec![("/registry.json".into(), registry_payload())]).await?;

    let inherited_path = std::env::var("PATH").unwrap_or_default();
    let merged_path = format!("{}:{inherited_path}", bin_dir.display());
    let registry_url = format!("{}/registry.json", server.url);

    let mut sync_command = world.command();
    sync_command
        .arg("harness")
        .arg("sync")
        .env("PATH", &merged_path)
        .env("ACPC_ACP_REGISTRY_URL", &registry_url);
    let synced = run_capture(&mut sync_command, 15).await;
    assert!(synced.success(), "harness sync failed: {}", synced.stderr);
    assert!(
        synced.stdout.contains("Synced 3 agent(s)"),
        "unexpected sync output: {}",
        synced.stdout
    );
    assert!(
        synced.stdout.contains("local-agent\t[PATH]"),
        "missing PATH resolution: {}",
        synced.stdout
    );
    assert!(
        synced.stdout.contains("npx-agent\t[npx:"),
        "missing npx resolution: {}",
        synced.stdout
    );

    let mut catalog_command = world.command();
    catalog_command
        .arg("harness")
        .arg("catalog")
        .env("PATH", &merged_path);
    let catalog = run_capture(&mut catalog_command, 15).await;
    assert!(
        catalog.success(),
        "offline catalog failed: {}",
        catalog.stderr
    );
    assert!(
        catalog.stdout.contains("local-agent\t[PATH]"),
        "offline cache missing entry: {}",
        catalog.stdout
    );

    let mut install_local_command = world.command();
    install_local_command
        .arg("harness")
        .arg("install")
        .arg("local-agent")
        .env("PATH", &merged_path);
    let install_local = run_capture(&mut install_local_command, 15).await;
    assert!(
        install_local.success(),
        "local install failed: {}",
        install_local.stderr
    );

    let mut install_denied_command = world.command();
    install_denied_command
        .arg("harness")
        .arg("install")
        .arg("npx-agent")
        .env("PATH", &merged_path);
    let install_denied = run_capture(&mut install_denied_command, 15).await;
    assert!(
        !install_denied.success(),
        "npx install should require --consent-runner"
    );
    assert!(
        install_denied.stderr.contains("--consent-runner"),
        "missing consent error: {}",
        install_denied.stderr
    );

    let mut install_consented_command = world.command();
    install_consented_command
        .arg("harness")
        .arg("install")
        .arg("npx-agent")
        .arg("--consent-runner")
        .env("PATH", &merged_path);
    let install_consented = run_capture(&mut install_consented_command, 15).await;
    assert!(
        install_consented.success(),
        "consented npx install failed: {}",
        install_consented.stderr
    );

    world.seed_fake_harness_as(
        "probe-target",
        &pty_mock_scenario(&world.fixture_log),
        false,
    );
    let mut probe_command = world.command();
    probe_command
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("harness")
        .arg("test")
        .arg("probe-target");
    let probe = run_capture(&mut probe_command, 15).await;
    assert!(probe.success(), "harness test failed: {}", probe.stderr);
    assert!(
        probe.stdout.contains("ACP v2") && probe.stdout.contains("pty-mock 0"),
        "unexpected probe output: {}",
        probe.stdout
    );
    Ok(())
}

fn update_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("acpc-x86_64-unknown-linux-gnu.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("acpc-aarch64-apple-darwin.tar.gz")
    } else {
        None
    }
}

#[tokio::test]
async fn self_update() -> anyhow::Result<()> {
    let Some(asset_name) = update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let install_dir = world.path("self-update-bin");
    std::fs::create_dir_all(&install_dir)?;
    let copied = install_dir.join("acpc");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &copied)?;

    let staging = world.path("update-staging");
    std::fs::create_dir_all(&staging)?;
    executable_script(&staging.join("acpc"), "#!/bin/sh\necho 'acpc 9.9.9-test'\n")?;
    let archive_path = world.path(asset_name);
    create_tar_gz(&archive_path, &staging, "acpc")?;
    let archive_bytes = std::fs::read(&archive_path)?;
    let digest = sha256_hex(&archive_bytes);
    let sums = format!("{digest}  {asset_name}\n").into_bytes();
    let meta = serde_json::to_vec(&json!({"tag_name": "9.9.9-test"}))?;

    let server = StaticHttpServer::start(vec![
        ("/releases/latest".into(), meta),
        (format!("/download/9.9.9-test/{asset_name}"), archive_bytes),
        ("/download/9.9.9-test/SHA256SUMS.txt".into(), sums),
    ])
    .await?;

    let release_api = format!("{}/releases", server.url);
    let release_download = format!("{}/download", server.url);

    let mut check_command = tokio::process::Command::new(&copied);
    check_command
        .arg("update")
        .arg("--check")
        .env("ACPC_RELEASE_API_URL", &release_api)
        .env("ACPC_RELEASE_DOWNLOAD_URL", &release_download)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let checked = run_capture(&mut check_command, 15).await;
    assert!(
        checked.success(),
        "update --check failed: {}",
        checked.stderr
    );
    assert!(
        checked.stdout.contains("9.9.9-test"),
        "unexpected check output: {}",
        checked.stdout
    );

    let mut update_command = tokio::process::Command::new(&copied);
    update_command
        .arg("update")
        .env("ACPC_RELEASE_API_URL", &release_api)
        .env("ACPC_RELEASE_DOWNLOAD_URL", &release_download)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let updated = run_capture(&mut update_command, 15).await;
    assert!(updated.success(), "update failed: {}", updated.stderr);
    assert!(
        updated.stdout.contains("9.9.9-test"),
        "unexpected update output: {}",
        updated.stdout
    );
    drop(server);

    let mut verify_command = tokio::process::Command::new(&copied);
    verify_command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let verify = run_capture(&mut verify_command, 10).await;
    assert!(
        verify.success() && verify.stdout.contains("acpc 9.9.9-test"),
        "binary was not replaced: {} {}",
        verify.stdout,
        verify.stderr
    );
    Ok(())
}

#[tokio::test]
async fn uninstall() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let install_dir = world.path("uninstall-bin");
    std::fs::create_dir_all(&install_dir)?;
    let data_keep = world.path("uninstall-data-keep");
    std::fs::create_dir_all(&data_keep)?;
    std::fs::write(data_keep.join("acpc.db"), "dummy")?;

    let bin_keep = install_dir.join("acpc-keep");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &bin_keep)?;

    let uninstall_command = |binary: &Path, data_dir: &Path, extra: &[&str]| {
        let mut command = tokio::process::Command::new(binary);
        command
            .arg("--data-dir")
            .arg(data_dir)
            .arg("uninstall")
            .args(extra)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        command
    };

    let denied = run_capture(&mut uninstall_command(&bin_keep, &data_keep, &[]), 10).await;
    assert!(
        !denied.success() && denied.stderr.contains("--yes"),
        "non-interactive uninstall without --yes should fail: {}",
        denied.stderr
    );
    assert!(
        bin_keep.exists(),
        "binary should remain when uninstall is refused"
    );

    let removed = run_capture(
        &mut uninstall_command(&bin_keep, &data_keep, &["--yes"]),
        10,
    )
    .await;
    assert!(
        removed.success(),
        "uninstall --yes failed: {}",
        removed.stderr
    );
    assert!(!bin_keep.exists(), "binary should be deleted");
    assert!(
        data_keep.join("acpc.db").exists(),
        "local data should be kept without --purge"
    );

    let fake_home = world.path("fake-home");
    std::fs::create_dir_all(&fake_home)?;
    let bashrc = fake_home.join(".bashrc");
    std::fs::write(
        &bashrc,
        format!(
            "export FOO=1\nexport PATH=\"{}:$PATH\"\n",
            install_dir.display()
        ),
    )?;
    let data_purge = world.path("uninstall-data-purge");
    std::fs::create_dir_all(&data_purge)?;
    std::fs::write(data_purge.join("acpc.db"), "dummy")?;
    let bin_purge = install_dir.join("acpc-purge");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &bin_purge)?;

    let mut purge_command = uninstall_command(&bin_purge, &data_purge, &["--purge", "-y"]);
    purge_command.env("HOME", &fake_home);
    let purged = run_capture(&mut purge_command, 10).await;
    assert!(
        purged.success(),
        "uninstall --purge -y failed: {}",
        purged.stderr
    );
    assert!(!bin_purge.exists(), "binary should be deleted on purge");
    assert!(!data_purge.exists(), "data dir should be deleted on purge");
    let bashrc_after = std::fs::read_to_string(&bashrc)?;
    assert_eq!(
        bashrc_after, "export FOO=1\n",
        "PATH line should be stripped from .bashrc: {bashrc_after:?}"
    );
    Ok(())
}

#[tokio::test]
async fn fullscreen_zero_arg_and_fusion() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;

    settle(800).await;
    pty.write_str("hello tui\r")?;
    wait_screen(&pty, "echo(model-alpha): hello tui", 15).await?;

    pty.write_str("/tiers\r")?;
    wait_screen(&pty, TOPOLOGY, 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen(&pty, "1-tier (Solo)");
    assert_screen(&pty, "2-tier (Lead + Workers)");

    pty.write(RIGHT)?;
    wait_screen(&pty, "unsaved changes", 5).await?;
    assert_screen(&pty, "Worker");

    pty.write(ESC)?;
    wait_screen(&pty, "Discard unsaved changes?", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write_str("/harnesses\r")?;
    wait_screen(&pty, "Configured", 5).await?;
    assert_screen(&pty, "ACP Registry");
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write_str("/model\r")?;
    wait_screen(&pty, TOPOLOGY, 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    pty.write(TAB)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Tier Model", 5).await?;
    assert_screen(&pty, "Alpha Fast");
    assert_screen(&pty, "Beta Deep");

    pty.write(ESC)?;
    settle(300).await;
    close_overlay_with_esc(&pty, TOPOLOGY).await?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write_str("/help\r")?;
    wait_screen(&pty, "Commands", 5).await?;
    pty.write(ESC)?;
    settle(200).await;

    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "fullscreen TUI exited with {:?}",
        outcome.status
    );

    let out = acpc_e2e::tui_support::plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha)") && out.contains("hello tui"),
        "missing echoed response"
    );
    assert!(
        out.contains("1-tier (Solo)") && out.contains("2-tier (Lead + Workers)"),
        "missing /tiers mode row"
    );
    assert!(
        out.contains("Configured") && out.contains("ACP Registry"),
        "missing /connect panes"
    );
    assert!(
        out.contains("Alpha Fast") && out.contains("Beta Deep"),
        "missing model picker rows"
    );
    assert!(
        !out.contains("local ACP meta-harness") && !out.contains("Quick actions"),
        "hype wording still rendered"
    );
    Ok(())
}
