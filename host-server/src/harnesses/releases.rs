use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, ensure};
use reqwest::Client;
use rust_i18n::t;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::definitions::Download;
use super::strings::{ANSWERED, NO_CHECKSUM, NOT_FOR_THIS_MACHINE};

const LONGEST_SILENCE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(super) struct Release {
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

pub(super) fn client() -> anyhow::Result<Client> {
    Ok(Client::builder()
        .user_agent("acpc-host")
        .connect_timeout(LONGEST_SILENCE)
        .read_timeout(LONGEST_SILENCE)
        .build()?)
}

pub(super) async fn newest(client: &Client, download: &Download) -> anyhow::Result<Release> {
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
            let address = format!("https://api.github.com/repos/{repository}/releases/latest");
            let release: GithubRelease = answer(client, &address).await?;
            let wanted = assets.get(machine);
            release
                .assets
                .into_iter()
                .find(|asset| Some(&asset.name) == wanted)
                .map(|asset| Release {
                    version: release.tag_name,
                    address: asset.browser_download_url,
                    sha256: asset
                        .digest
                        .as_deref()
                        .and_then(|digest| digest.strip_prefix("sha256:"))
                        .unwrap_or_default()
                        .to_owned(),
                })
        }
    };
    let release =
        release.with_context(|| t!(NOT_FOR_THIS_MACHINE, machine = machine).into_owned())?;
    ensure!(release.sha256.len() == 64, t!(NO_CHECKSUM).into_owned());
    Ok(release)
}

async fn answer<T: DeserializeOwned>(client: &Client, address: &str) -> anyhow::Result<T> {
    let answer = client.get(address).send().await?;
    ensure!(
        answer.status().is_success(),
        t!(ANSWERED, address = address, status = answer.status()).into_owned()
    );
    Ok(answer.json().await?)
}
