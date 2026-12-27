use std::path::Path;

use anyhow::{Context, ensure};
use reqwest::Client;
use rust_i18n::t;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use super::releases::Release;
use super::strings::{ANSWERED, WRONG_CHECKSUM};

pub(crate) async fn download(
    client: &Client,
    release: &Release,
    folder: &Path,
) -> anyhow::Result<NamedTempFile> {
    let mut answer = client.get(&release.address).send().await?;
    ensure!(
        answer.status().is_success(),
        t!(
            ANSWERED,
            address = release.address,
            status = answer.status()
        )
        .into_owned()
    );
    let archive = tempfile::Builder::new()
        .prefix("downloading-")
        .tempfile_in(folder)?;
    let mut file = tokio::fs::File::from_std(archive.reopen()?);
    let mut sum = Sha256::new();
    while let Some(part) = answer
        .chunk()
        .await
        .with_context(|| release.address.clone())?
    {
        sum.update(&part);
        file.write_all(&part).await?;
    }
    file.shutdown().await?;
    ensure!(
        hex::encode(sum.finalize()).eq_ignore_ascii_case(&release.sha256),
        t!(WRONG_CHECKSUM).into_owned()
    );
    Ok(archive)
}

pub(crate) fn unpack(archive: &NamedTempFile, folder: &Path) -> anyhow::Result<()> {
    let archive = flate2::read::GzDecoder::new(archive.reopen()?);
    Ok(tar::Archive::new(archive).unpack(folder)?)
}
