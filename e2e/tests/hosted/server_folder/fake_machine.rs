use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use acpc_e2e::{resolve_acpc_host_bin, target_binary, workspace_root};
use anyhow::Context;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::net::TcpListener;

const TIME_FOR_A_COMMAND: Duration = Duration::from_secs(100);
pub(super) const BROKEN: &str = "9.9.9-broken";

pub(super) struct FakeMachine {
    home: TempDir,
    releases: Releases,
}

#[derive(Clone)]
struct Releases {
    origin: String,
    newest: Arc<Mutex<String>>,
}

fn archive(files: &[(&str, &str)]) -> anyhow::Result<Vec<u8>> {
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    for (name, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        archive.append_data(&mut header, name, content.as_bytes())?;
    }
    let mut encoder = archive.into_inner()?;
    encoder.flush()?;
    Ok(encoder.finish()?)
}

fn file_of_release(version: &str, name: &str) -> anyhow::Result<Vec<u8>> {
    if name.starts_with("cloudflared") {
        return Ok(b"#!/bin/sh\nexec sleep 600\n".to_vec());
    }
    if name.starts_with("acpc-web") {
        let page = format!("<html><head></head><body>web app {version}</body></html>");
        let rules = std::fs::read_to_string(workspace_root().join("web/public/_headers"))?;
        return archive(&[("index.html", &page), ("_headers", &rules)]);
    }
    let program = resolve_acpc_host_bin();
    let script = if version == BROKEN {
        "#!/bin/sh\nexit 1\n".to_owned()
    } else {
        format!("#!/bin/sh\nexec '{}' \"$@\"\n", program.display())
    };
    archive(&[("acpc-host", &script)])
}

impl Releases {
    async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let releases = Self {
            origin: format!("http://{}", listener.local_addr()?),
            newest: Arc::new(Mutex::new("9.9.8".to_owned())),
        };
        let answering = releases.clone();
        let router = axum::Router::new().fallback(move |address: Uri| {
            let answer = answering.answer(address.path());
            async move { answer.unwrap_or_else(|| StatusCode::NOT_FOUND.into_response()) }
        });
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(releases)
    }

    fn answer(&self, path: &str) -> Option<Response> {
        if let Some(file) = path.strip_prefix("/files/") {
            let (version, name) = file.split_once('/')?;
            return Some(file_of_release(version, name).ok()?.into_response());
        }
        let (repository, release) = path.strip_prefix("/repos/")?.split_once("/releases/")?;
        let machine = std::env::consts::ARCH;
        let host = format!("acpc-host-{machine}-unknown-linux-gnu.tar.gz");
        let names = match repository {
            "cloudflare/cloudflared" => vec!["cloudflared-linux-amd64", "cloudflared-linux-arm64"],
            "Junxiao-Liao/acpc" => vec![host.as_str(), "acpc-web-dist.tar.gz"],
            _ => return None,
        };
        let newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        let version = release.strip_prefix("tags/").unwrap_or(&newest);
        let assets: Option<Vec<_>> = names
            .into_iter()
            .map(|name| {
                let content = file_of_release(version, name).ok()?;
                Some(json!({
                    "name":name,
                    "browser_download_url":format!("{}/files/{version}/{name}", self.origin),
                    "digest":format!("sha256:{}", hex::encode(Sha256::digest(content))),
                }))
            })
            .collect();
        Some(axum::Json(json!({"tag_name":version,"assets":assets?})).into_response())
    }
}

fn write_program(path: &Path, text: &str) -> anyhow::Result<()> {
    std::fs::write(path, text)?;
    Ok(std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(0o755),
    )?)
}

impl FakeMachine {
    pub(super) async fn start() -> anyhow::Result<Self> {
        let machine = Self {
            home: acpc_e2e::temporary_folder()?,
            releases: Releases::start().await?,
        };
        let programs = machine.home.path().join("bin");
        std::fs::create_dir(&programs)?;
        let systemctl = workspace_root().join("e2e/tests/hosted/server_folder/fake_systemctl.sh");
        std::fs::copy(systemctl, programs.join("systemctl"))?;
        write_program(
            &programs.join("systemctl"),
            &std::fs::read_to_string(programs.join("systemctl"))?,
        )?;
        std::os::unix::fs::symlink(target_binary("mock_podman"), programs.join("podman"))?;
        machine.stay_after_sign_out(false)?;
        Ok(machine)
    }

    pub(super) fn stay_after_sign_out(&self, stays: bool) -> anyhow::Result<()> {
        let answer = if stays { "yes" } else { "no" };
        write_program(
            &self.home.path().join("bin/loginctl"),
            &format!("#!/bin/sh\necho Linger={answer}\n"),
        )
    }

    pub(super) fn publish(&self, version: &str) {
        let mut newest = self
            .releases
            .newest
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        version.clone_into(&mut newest);
    }

    pub(super) fn home(&self) -> &Path {
        self.home.path()
    }

    pub(super) fn server(&self) -> PathBuf {
        self.home.path().join("acpc-server")
    }

    fn variables(&self) -> anyhow::Result<[(&'static str, String); 4]> {
        let path = std::env::var("PATH")?;
        let programs = self.home.path().join("bin");
        Ok([
            ("HOME", self.home.path().display().to_string()),
            ("USER", "tester".to_owned()),
            ("PATH", format!("{}:{path}", programs.display())),
            ("GITHUB_API_URL", self.releases.origin.clone()),
        ])
    }

    pub(super) async fn run(
        &self,
        program: &Path,
        args: &[&str],
        answers: &[&str],
    ) -> anyhow::Result<Output> {
        use tokio::io::AsyncWriteExt;

        let mut child = tokio::process::Command::new(program)
            .args(args)
            .envs(self.variables()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().context("standard input")?;
        let text: String = answers.iter().map(|answer| format!("{answer}\n")).collect();
        let _ = stdin.write_all(text.as_bytes()).await;
        drop(stdin);
        Ok(tokio::time::timeout(TIME_FOR_A_COMMAND, child.wait_with_output()).await??)
    }
}

impl Drop for FakeMachine {
    fn drop(&mut self) {
        for name in ["acpc-server.service", "acpc-tunnel.service"] {
            let _ = std::process::Command::new(self.home.path().join("bin/systemctl"))
                .args(["--user", "stop", name])
                .env("HOME", self.home.path())
                .status();
        }
    }
}
