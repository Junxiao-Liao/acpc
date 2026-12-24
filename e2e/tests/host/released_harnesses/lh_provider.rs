use std::{ffi::OsString, fs, path::Path};

use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
use tokio::process::Command;

use super::NATIVE_MODEL;

pub(super) fn clean_command(command: &mut Command, home: &Path, path: &OsString) {
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", home)
        .kill_on_drop(true);
}

pub(super) struct ProviderFixture<'a> {
    pub(super) id: &'a str,
    pub(super) static_model: &'a str,
    pub(super) dynamic_catalog: bool,
}
pub(super) const STATIC_PROVIDER: ProviderFixture<'_> = ProviderFixture {
    id: "acpcfixture",
    static_model: NATIVE_MODEL,
    dynamic_catalog: false,
};

pub(super) async fn install_provider(
    lh: &Path,
    world: &AcpcWorld,
    home: &Path,
    path: &OsString,
    base_url: &str,
    spec: ProviderFixture<'_>,
) -> anyhow::Result<()> {
    let ProviderFixture {
        id,
        static_model,
        dynamic_catalog,
    } = spec;
    let catalog = if dynamic_catalog {
        format!("catalog_url = \"{base_url}/models\"\ncatalog_reader = \"openai-list\"\n")
    } else {
        String::new()
    };
    let extension = world.path(&format!("{id}-provider"));
    fs::create_dir(&extension)?;
    fs::write(extension.join("main.lua"), "")?;
    fs::write(
        extension.join("extension.toml"),
        format!(
            r#"name = "{id}fixture"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "{id}"
base_url = "{base_url}"
{catalog}format = "chat-completions"

[provider.auth]
kind = "none"

[[provider.models]]
id = "{static_model}"
context_window = 32768
input_image = false
"#
        ),
    )?;
    let mut command = Command::new(lh);
    clean_command(&mut command, home, path);
    command
        .arg("install")
        .arg(&extension)
        .current_dir(&world.workspace);
    let installed = run_capture(&mut command, 20).await;
    assert!(
        installed.success(),
        "fixture provider install: {installed:?}"
    );
    Ok(())
}

pub(super) async fn prepare_workspace(
    world: &AcpcWorld,
    home: &Path,
    path: &OsString,
) -> anyhow::Result<()> {
    fs::create_dir(home)?;
    let mut git = Command::new("git");
    clean_command(&mut git, home, path);
    git.args(["init", "-q"]).current_dir(&world.workspace);
    let initialized = run_capture(&mut git, 10).await;
    assert!(initialized.success(), "fixture Git init: {initialized:?}");
    Ok(())
}
