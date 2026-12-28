use acpc_e2e::failure_details::ShownAsyncCommand;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::hosted_support::cloud_runtime::write_runtime_fixture;
use acpc_e2e::resolve_acpc_host_bin;
use anyhow::Context;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

struct Containers {
    root: TempDir,
    runtime: PathBuf,
}

impl Containers {
    fn new() -> anyhow::Result<Self> {
        let root = acpc_e2e::temporary_folder()?;
        std::fs::create_dir(root.path().join("mock-podman"))?;
        let runtime = write_runtime_fixture(&root.path().join("runtime"), false, false)?;
        Ok(Self { root, runtime })
    }

    fn known(&self) -> PathBuf {
        self.root.path().join("mock-podman")
    }

    fn remember(&self, name: &str, labels: &Value, status: &str) -> anyhow::Result<()> {
        let record = json!({"labels":labels,"status":status});
        std::fs::write(
            self.known().join(format!("{name}.json")),
            record.to_string(),
        )?;
        Ok(())
    }

    fn names(&self) -> anyhow::Result<BTreeSet<String>> {
        std::fs::read_dir(self.known())?
            .map(|entry| {
                let name = entry?.file_name().to_string_lossy().into_owned();
                Ok(name.trim_end_matches(".json").to_owned())
            })
            .collect()
    }

    async fn check(&self) -> anyhow::Result<std::process::Output> {
        Ok(tokio::process::Command::new(resolve_acpc_host_bin())
            .arg("--check-agents-config")
            .arg(&self.runtime)
            .env("HOME", self.root.path())
            .shown_output()
            .await?)
    }
}

fn owner_of_this_test() -> anyhow::Result<String> {
    let stat = std::fs::read_to_string("/proc/self/stat")?;
    let (_, after_name) = stat.rsplit_once(')').context("unexpected process entry")?;
    let started = after_name
        .split_whitespace()
        .nth(19)
        .context("process entry without its start")?;
    Ok(format!("{}:{started}", std::process::id()))
}

#[tokio::test]
async fn containers_of_a_dead_host_are_removed_and_those_of_a_living_one_stay() -> anyhow::Result<()>
{
    let containers = Containers::new()?;
    let same_process_id_other_start = json!({"io.acpc.owner":format!("{}:1", std::process::id())});
    containers.remember("acpc-hosted-dead", &same_process_id_other_start, "running")?;
    containers.remember(
        "acpc-ws-living",
        &json!({"io.acpc.owner":owner_of_this_test()?}),
        "running",
    )?;
    let earlier_version = json!({"io.acpc.owner_pid":"1"});
    containers.remember("acpc-hosted-ended", &earlier_version, "exited")?;
    containers.remember("acpc-hosted-running", &earlier_version, "running")?;
    containers.remember("somebody-else", &json!({}), "exited")?;
    let output = containers.check().await?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let left: Vec<_> = containers.names()?.into_iter().collect();
    assert_eq!(
        left,
        ["acpc-hosted-running", "acpc-ws-living", "somebody-else"]
    );
    Ok(())
}

#[tokio::test]
async fn a_container_has_room_and_no_end_time_and_goes_with_its_chat() -> anyhow::Result<()> {
    let containers = Containers::new()?;
    let home = (
        "HOME".to_owned(),
        containers.root.path().display().to_string(),
    );
    let (host, token) =
        HostedHost::start_secret_chat_host(containers.root.path(), &containers.runtime, &[home])
            .await?;
    let (status, chat) = host
        .api_json(Method::POST, "/api/secret-chats", &token, None)
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{chat}");
    let names = containers.names()?;
    let name = names.first().context("no container was started")?;
    let record = std::fs::read_to_string(containers.known().join(format!("{name}.json")))?;
    for expected in [
        "\"--memory=1024m\"",
        "\"--cpus=2\"",
        "\"--pids-limit=1024\"",
        "/home:/tmp:rw,Z,nodev,nosuid,noexec",
        "/workspace:/workspace:rw,Z,nodev,nosuid,noexec",
        "\"--network=none\"",
        "\"--read-only\"",
        "\"--cap-drop=all\"",
        "\"--security-opt=no-new-privileges\"",
    ] {
        assert!(record.contains(expected), "{expected}: {record}");
    }
    assert!(!record.contains("--timeout"), "{record}");
    let id = chat["id"].as_str().context("chat without an id")?;
    let (status, body) = host
        .api_json(
            Method::DELETE,
            &format!("/api/secret-chats/{id}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(containers.names()?.is_empty(), "{:?}", containers.names()?);
    Ok(())
}

#[tokio::test]
async fn a_container_that_ran_out_of_memory_says_so() -> anyhow::Result<()> {
    let containers = Containers::new()?;
    let runtime: &Path = &containers.runtime;
    let mut config: Value = serde_json::from_slice(&std::fs::read(runtime)?)?;
    config["own_harnesses"]["agent"]["args"] = json!(["--out-of-memory"]);
    std::fs::write(runtime, serde_json::to_vec(&config)?)?;
    let output = containers.check().await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    assert!(problem.contains("Out of memory (1024 MB)"), "{problem}");
    assert!(containers.names()?.is_empty(), "{:?}", containers.names()?);
    Ok(())
}
