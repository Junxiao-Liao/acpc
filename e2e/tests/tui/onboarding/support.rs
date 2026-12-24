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
    assert_screen_absent, close_overlay_with_esc, create_tar_gz, exit_tui, focus_row_down, settle,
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
pub fn executable_script(path: &Path, body: &str) -> anyhow::Result<()> {
    std::fs::write(path, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
