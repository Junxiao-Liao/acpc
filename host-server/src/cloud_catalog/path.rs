use std::fs::Metadata;
use std::io::ErrorKind;
use std::path::Path;

use rust_i18n::t;

#[cfg(unix)]
use super::strings::CLOUD_CATALOG_DIRECTORY_MUST_BE_PRIVATE;
use super::strings::INVALID_CLOUD_CATALOG_PATH;

pub(super) fn validate(path: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        path.is_absolute(),
        t!(INVALID_CLOUD_CATALOG_PATH).to_string()
    );
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => anyhow::ensure!(
            metadata.is_file(),
            t!(INVALID_CLOUD_CATALOG_PATH).to_string()
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!(t!(INVALID_CLOUD_CATALOG_PATH).to_string()))?;
    let metadata = std::fs::metadata(parent)?;
    anyhow::ensure!(
        metadata.is_dir(),
        t!(INVALID_CLOUD_CATALOG_PATH).to_string()
    );
    validate_private_parent(&metadata)
}

#[cfg(unix)]
fn validate_private_parent(parent: &Metadata) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    anyhow::ensure!(
        parent.permissions().mode() & 0o077 == 0,
        t!(CLOUD_CATALOG_DIRECTORY_MUST_BE_PRIVATE).to_string()
    );
    Ok(())
}

#[cfg(not(unix))]
fn validate_private_parent(_parent: &Metadata) -> anyhow::Result<()> {
    Ok(())
}
