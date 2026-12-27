use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, ensure};
use reqwest::Client;
use rust_i18n::t;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::strings::{ANSWERED, NO_CHECKSUM, NOT_FOR_THIS_MACHINE};

const LONGEST_SILENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Download {
    Registry {
        agent: String,
        #[serde(default = "official_registry")]
        address: String,
    },
    Github {
        repository: String,
        assets: BTreeMap<String, String>,
    },
}

fn official_registry() -> String {
    acpc_core::acp_registry::OFFICIAL_ACP_REGISTRY_URL.to_owned()
}

#[derive(Clone)]
pub(crate) struct Release {
    pub version: String,
    pub address: String,
    pub sha256: String,
}

#[derive(Deserialize)]
struct Registry {
    agents: Vec<Agent>,
}

#[derive(Deserialize)]
struct Agent {
    id: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    distribution: Distribution,
}

#[derive(Default, Deserialize)]
struct Distribution {
    #[serde(default)]
    binary: BTreeMap<String, Binary>,
}

#[derive(Deserialize)]
struct Binary {
    archive: String,
    #[serde(default)]
    sha256: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

pub(crate) fn client() -> anyhow::Result<Client> {
    Ok(Client::builder()
        .user_agent("acpc-host")
        .connect_timeout(LONGEST_SILENCE)
        .read_timeout(LONGEST_SILENCE)
        .build()?)
}

pub(crate) async fn newest(client: &Client, download: &Download) -> anyhow::Result<Release> {
    let machine = std::env::consts::ARCH;
    let release = match download {
        Download::Registry { agent, address } => {
            let registry: Registry = answer(client, address).await?;
            registry
                .agents
                .into_iter()
                .find(|known| known.id == *agent)
                .and_then(|mut known| {
                    let binary = known
                        .distribution
                        .binary
                        .remove(&format!("linux-{machine}"))?;
                    Some(Release {
                        version: known.version,
                        address: binary.archive,
                        sha256: binary.sha256,
                    })
                })
        }
        Download::Github { repository, assets } => {
            let release = github_release(client, repository, None).await?;
            assets.get(machine).and_then(|name| release.asset(name))
        }
    };
    let release =
        release.with_context(|| t!(NOT_FOR_THIS_MACHINE, machine = machine).into_owned())?;
    release.with_checksum()
}

impl Release {
    fn with_checksum(self) -> anyhow::Result<Self> {
        ensure!(self.sha256.len() == 64, t!(NO_CHECKSUM).into_owned());
        Ok(self)
    }
}

impl GithubRelease {
    fn asset(self, name: &str) -> Option<Release> {
        let asset = self.assets.into_iter().find(|asset| asset.name == name)?;
        let sha256 = asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .unwrap_or_default()
            .to_owned();
        Some(Release {
            version: self.tag_name,
            address: asset.browser_download_url,
            sha256,
        })
    }
}

async fn github_release(
    client: &Client,
    repository: &str,
    tag: Option<&str>,
) -> anyhow::Result<GithubRelease> {
    let github = std::env::var("GITHUB_API_URL");
    let github = github.as_deref().unwrap_or("https://api.github.com");
    let release = tag.map_or_else(|| "latest".to_owned(), |tag| format!("tags/{tag}"));
    let address = format!("{github}/repos/{repository}/releases/{release}");
    answer(client, &address).await
}

pub(crate) async fn github_file(
    client: &Client,
    repository: &str,
    tag: Option<&str>,
    name: &str,
) -> anyhow::Result<Release> {
    github_release(client, repository, tag)
        .await?
        .asset(name)
        .with_context(|| t!(NOT_FOR_THIS_MACHINE, machine = std::env::consts::ARCH).into_owned())?
        .with_checksum()
}

async fn answer<T: DeserializeOwned>(client: &Client, address: &str) -> anyhow::Result<T> {
    let answer = client.get(address).send().await?;
    ensure!(
        answer.status().is_success(),
        t!(ANSWERED, address = address, status = answer.status()).into_owned()
    );
    Ok(answer.json().await?)
}
