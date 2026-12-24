pub use std::collections::BTreeMap;
pub use std::path::Path;
pub use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
pub use acpc_e2e::fake_acp_spec::{
    FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, finish, text,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use serde_json::json;
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, LEFT, RIGHT, StaticHttpServer, TAB, UP, add_harness_command, assert_screen,
    assert_screen_absent, close_overlay_with_esc, exit_tui, focus_row_down, settle,
    sha256_hex, wait_screen, wait_screen_clear,
};
pub const COMPOSER: &str = "Type a message · / commands · @ files";
pub const TOPOLOGY: &str = "Topology";
pub fn effort_options(values: &[&str]) -> Vec<FakeOptionSpec> {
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
pub fn mock_controls() -> FakeControlSpec {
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
pub fn pty_mock_scenario(log_file: &Path) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(log_file.display().to_string());
    scenario.controls = mock_controls();
    scenario
}
pub fn spawn_tui(world: &AcpcWorld, env: &[(String, String)]) -> anyhow::Result<PtySessionHandle> {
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
pub fn deterministic_binary_noise(len: usize) -> Vec<u8> {
    let mut state = 0x6a09e667f3bcc909u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        })
        .collect()
}

pub fn copy_update_binary(path: &Path) -> anyhow::Result<()> {
    std::fs::copy(acpc_e2e::target_binary("mock_acpc_version"), path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

pub fn powershell_quote(path: &Path) -> String {
    path.display().to_string().replace('\'', "''")
}

pub fn create_windows_zip(staging: &Path, archive: &Path) -> anyhow::Result<()> {
    let command = format!(
        "Compress-Archive -LiteralPath '{}','{}' -DestinationPath '{}' -Force",
        powershell_quote(&staging.join("acpc.exe")),
        powershell_quote(&staging.join("noise.bin")),
        powershell_quote(archive)
    );
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &command])
        .status()?;
    assert!(status.success(), "Compress-Archive failed: {status}");
    Ok(())
}

fn create_update_tar(staging: &Path, archive: &Path) -> anyhow::Result<()> {
    let output = std::fs::File::create(archive)?;
    let encoder = flate2::write::GzEncoder::new(output, flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.append_path_with_name(staging.join("acpc"), "acpc")?;
    builder.append_path_with_name(staging.join("noise.bin"), "noise.bin")?;
    let encoder = builder.into_inner()?;
    encoder.finish()?;
    Ok(())
}

pub fn noisy_update_archive(
    world: &AcpcWorld,
    asset_name: &str,
    noise_bytes: usize,
) -> anyhow::Result<Vec<u8>> {
    let staging = world.path(format!("progress-update-staging-{asset_name}"));
    std::fs::create_dir_all(&staging)?;
    let archive_path = world.path(asset_name);
    std::fs::write(
        staging.join("noise.bin"),
        deterministic_binary_noise(noise_bytes),
    )?;
    if asset_name.ends_with(".zip") {
        copy_update_binary(&staging.join("acpc.exe"))?;
        create_windows_zip(&staging, &archive_path)?;
    } else {
        copy_update_binary(&staging.join("acpc"))?;
        create_update_tar(&staging, &archive_path)?;
    }
    Ok(std::fs::read(&archive_path)?)
}

pub fn prepend_path(directory: &Path) -> anyhow::Result<String> {
    let mut paths = vec![directory.to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let joined = std::env::join_paths(paths)?;
    let text = joined
        .into_string()
        .map_err(|_| anyhow::anyhow!("PATH is not valid UTF-8"))?;
    Ok(text)
}

pub fn install_mock_launcher(directory: &Path, name: &str) -> anyhow::Result<()> {
    let target = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(acpc_e2e::target_binary("mock_harness_launcher"), target)?;
    Ok(())
}
