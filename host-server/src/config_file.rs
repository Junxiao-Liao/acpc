use std::io::Read;
use std::path::Path;

use anyhow::{Context, anyhow, ensure};
use rust_i18n::t;
use serde::de::DeserializeOwned;

use crate::strings::{CONFIG_FILE_TOO_LARGE, CONFIG_FILE_UNREADABLE, FAILED_BECAUSE};

const LARGEST_FILE: u64 = 4 * 1024 * 1024;

pub(crate) async fn read<T: DeserializeOwned + Send + 'static>(path: &Path) -> anyhow::Result<T> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || parse(&read_bytes(&path)?)).await?
}

pub(crate) fn invalid(field: &str, fault: &str) -> anyhow::Error {
    anyhow!(t!(FAILED_BECAUSE, failure = field, reason = t!(fault)).into_owned())
}

fn read_bytes(path: &Path) -> anyhow::Result<Vec<u8>> {
    let unreadable = || t!(CONFIG_FILE_UNREADABLE, path = path.display()).into_owned();
    let file = std::fs::File::open(path).with_context(unreadable)?;
    let mut bytes = Vec::new();
    file.take(LARGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .with_context(unreadable)?;
    ensure!(
        bytes.len() as u64 <= LARGEST_FILE,
        t!(
            CONFIG_FILE_TOO_LARGE,
            path = path.display(),
            megabytes = LARGEST_FILE / 1024 / 1024
        )
        .to_string()
    );
    Ok(bytes)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> anyhow::Result<T> {
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let value = serde_path_to_error::deserialize(&mut json).map_err(|error| {
        let field = error.path().to_string();
        let fault = without_found_value(&error.inner().to_string());
        match field.as_str() {
            "." => anyhow!(fault),
            field => anyhow!(t!(FAILED_BECAUSE, failure = field, reason = fault).into_owned()),
        }
    })?;
    json.end().map_err(|error| anyhow!(error.to_string()))?;
    Ok(value)
}

fn without_found_value(fault: &str) -> String {
    let names_found_value = fault.starts_with("invalid type") || fault.starts_with("invalid value");
    match fault.rsplit_once(", expected ") {
        Some((_, expected)) if names_found_value => format!("expected {expected}"),
        _ => fault.to_owned(),
    }
}
