use std::path::{Path, PathBuf};

use acpc_core::private_fs::{create_private_dir_all, set_executable_private};
use reqwest::Client;
use rust_i18n::t;

use super::strings::DOWNLOADING;
use super::{ServerFolder, say};
use crate::downloads::{Release, download, github_file, unpack};

const ACPC: &str = "Junxiao-Liao/acpc";
const CLOUDFLARED: &str = "cloudflare/cloudflared";
const WEB_APP: &str = "acpc-web-dist.tar.gz";
pub(super) const HOST_PROGRAM: &str = "acpc-host";
const TUNNEL_PROGRAM: &str = "cloudflared";

pub(super) struct Programs {
    folder: PathBuf,
    client: Client,
}

fn name_in_releases() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

fn host_archive() -> String {
    format!(
        "{HOST_PROGRAM}-{}-unknown-linux-gnu.tar.gz",
        std::env::consts::ARCH
    )
}

impl Programs {
    pub(super) fn in_folder(folder: PathBuf) -> anyhow::Result<Self> {
        create_private_dir_all(&folder)?;
        Ok(Self {
            folder,
            client: crate::downloads::client()?,
        })
    }

    pub(super) async fn newest_version(&self) -> anyhow::Result<String> {
        let newest = github_file(&self.client, ACPC, None, &host_archive()).await?;
        Ok(newest.version)
    }

    async fn fetch(
        &self,
        release: &Release,
        name: &str,
    ) -> anyhow::Result<tempfile::NamedTempFile> {
        say(&t!(DOWNLOADING, name = name, version = release.version));
        download(&self.client, release, &self.folder).await
    }

    pub(super) async fn take_this_program(&self) -> anyhow::Result<()> {
        let (this, wanted) = (std::env::current_exe()?, self.folder.join(HOST_PROGRAM));
        let version = env!("CARGO_PKG_VERSION");
        if this == wanted && self.folder.join("web").is_dir() {
            return Ok(());
        }
        if this != wanted {
            let folder = self.folder.clone();
            tokio::task::spawn_blocking(move || {
                let copy = tempfile::NamedTempFile::new_in(folder)?;
                std::fs::copy(this, copy.path())?;
                put(copy, &wanted)
            })
            .await??;
        }
        self.fetch_web_app(version).await
    }

    pub(super) async fn fetch_host(&self, version: &str) -> anyhow::Result<()> {
        let release = github_file(&self.client, ACPC, Some(version), &host_archive()).await?;
        let archive = self.fetch(&release, HOST_PROGRAM).await?;
        unpack(&archive, &self.folder)?;
        set_executable_private(&self.folder.join(HOST_PROGRAM))?;
        self.fetch_web_app(version).await
    }

    async fn fetch_web_app(&self, version: &str) -> anyhow::Result<()> {
        let release = github_file(&self.client, ACPC, Some(version), WEB_APP).await?;
        let archive = self.fetch(&release, WEB_APP).await?;
        let unpacked = tempfile::Builder::new()
            .prefix("unpacking-")
            .tempdir_in(&self.folder)?;
        unpack(&archive, unpacked.path())?;
        let web_app = self.folder.join("web");
        if web_app.exists() {
            std::fs::remove_dir_all(&web_app)?;
        }
        Ok(std::fs::rename(unpacked.keep(), web_app)?)
    }

    pub(super) async fn fetch_tunnel(&self) -> anyhow::Result<()> {
        let name = format!("{TUNNEL_PROGRAM}-linux-{}", name_in_releases());
        let release = github_file(&self.client, CLOUDFLARED, None, &name).await?;
        let program = self.fetch(&release, TUNNEL_PROGRAM).await?;
        put(program, &self.folder.join(TUNNEL_PROGRAM))
    }

    pub(super) fn has_tunnel(&self) -> bool {
        self.folder.join(TUNNEL_PROGRAM).is_file()
    }
}

fn put(program: tempfile::NamedTempFile, wanted: &Path) -> anyhow::Result<()> {
    set_executable_private(program.path())?;
    program.persist(wanted)?;
    Ok(())
}

pub(super) struct Exchange {
    now: PathBuf,
    pub next: PathBuf,
    before: PathBuf,
}

impl Exchange {
    pub(super) fn prepare(server: &ServerFolder) -> anyhow::Result<Self> {
        let exchange = Self {
            now: server.programs(),
            next: server.path().join("programs-next"),
            before: server.path().join("programs-before"),
        };
        for left_over in [&exchange.next, &exchange.before] {
            if left_over.exists() {
                std::fs::remove_dir_all(left_over)?;
            }
        }
        Ok(exchange)
    }

    pub(super) fn swap(&self) -> anyhow::Result<()> {
        std::fs::rename(&self.now, &self.before)?;
        Ok(std::fs::rename(&self.next, &self.now)?)
    }

    pub(super) fn swap_back(&self) -> anyhow::Result<()> {
        std::fs::remove_dir_all(&self.now)?;
        Ok(std::fs::rename(&self.before, &self.now)?)
    }

    pub(super) fn finish(self) -> anyhow::Result<()> {
        Ok(std::fs::remove_dir_all(self.before)?)
    }
}
