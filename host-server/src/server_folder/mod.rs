mod backups;
mod machine;
mod programs;
mod questions;
mod services;
mod settings_files;
mod setup;
mod strings;
mod update;

use std::path::{Path, PathBuf};

use acpc_core::private_fs::write_private_file;
use anyhow::Context;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

pub use backups::restore;
pub(crate) use backups::{back_up_daily, newest_backup};
pub use setup::{ask_new_password, set_up};
pub use update::update;

use self::strings::{NO_HOME_FOLDER, NOT_SET_UP};

const USUAL_NAME: &str = "acpc-server";

#[derive(Clone)]
pub struct ServerFolder(PathBuf);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerSettings {
    pub port: u16,
    pub has_tunnel: bool,
}

#[expect(clippy::print_stdout, reason = "progress and results of a command")]
fn say(text: &str) {
    println!("{text}");
}

impl ServerFolder {
    pub fn open(chosen: Option<PathBuf>) -> anyhow::Result<Self> {
        let folder = match chosen {
            Some(folder) => folder,
            None => home()?.join(USUAL_NAME),
        };
        Ok(Self(std::path::absolute(folder)?))
    }

    pub fn auth_config(&self) -> PathBuf {
        self.0.join("auth.json")
    }

    pub fn agents_config(&self) -> PathBuf {
        self.0.join("agents.json")
    }

    pub fn web_app(&self) -> PathBuf {
        self.programs().join("web")
    }

    pub async fn settings(&self) -> anyhow::Result<ServerSettings> {
        crate::config_file::read(&self.settings_file())
            .await
            .with_context(|| t!(NOT_SET_UP, folder = self.0.display()).into_owned())
    }

    fn save_settings(&self, settings: ServerSettings) -> anyhow::Result<()> {
        let text = serde_json::to_vec_pretty(&settings)?;
        Ok(write_private_file(&self.settings_file(), &text)?)
    }

    fn settings_file(&self) -> PathBuf {
        self.0.join("server.json")
    }

    fn secrets(&self) -> PathBuf {
        self.0.join("secrets.env")
    }

    fn tunnel_token(&self) -> PathBuf {
        self.0.join("tunnel-token")
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    fn database(&self) -> PathBuf {
        self.data().join("cloud.sqlite3")
    }

    fn agents(&self) -> PathBuf {
        self.0.join("agents")
    }

    pub(crate) fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }

    fn programs(&self) -> PathBuf {
        self.0.join("programs")
    }

    pub fn folder(&self) -> PathBuf {
        self.0.clone()
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

fn home() -> anyhow::Result<PathBuf> {
    std::env::home_dir().with_context(|| t!(NO_HOME_FOLDER).into_owned())
}
