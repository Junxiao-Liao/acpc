use std::io::ErrorKind;
use std::path::Path;

use rust_i18n::t;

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
    anyhow::ensure!(
        acpc_core::private_fs::is_private_directory(&metadata),
        t!(
            CLOUD_CATALOG_DIRECTORY_MUST_BE_PRIVATE,
            folder = parent.display()
        )
        .to_string()
    );
    Ok(())
}
