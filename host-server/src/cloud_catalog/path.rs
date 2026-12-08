use std::fs::Metadata;
use std::io::ErrorKind;
use std::path::Path;

pub(super) fn validate(path: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(path.is_absolute(), "invalid cloud catalog path");
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => anyhow::ensure!(metadata.is_file(), "invalid cloud catalog path"),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("invalid cloud catalog path"))?;
    let metadata = std::fs::metadata(parent)?;
    anyhow::ensure!(metadata.is_dir(), "invalid cloud catalog path");
    validate_private_parent(&metadata)
}

#[cfg(unix)]
fn validate_private_parent(parent: &Metadata) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    anyhow::ensure!(
        parent.permissions().mode() & 0o077 == 0,
        "cloud catalog directory must be private"
    );
    Ok(())
}

#[cfg(not(unix))]
fn validate_private_parent(_parent: &Metadata) -> anyhow::Result<()> {
    Ok(())
}
