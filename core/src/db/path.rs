use std::fs::{DirBuilder, OpenOptions};
use std::path::{Path, PathBuf};

use anyhow::Context;

pub fn prepare_database_path(data_dir: &Path, file_name: &str) -> anyhow::Result<PathBuf> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    restrict_dir_mode(&mut builder);
    builder.create(data_dir).with_context(|| {
        format!(
            "failed to create local acpc directory {}",
            data_dir.display()
        )
    })?;
    let database_path = data_dir.join(file_name);
    create_private_file(&database_path)?;
    Ok(database_path)
}

pub fn create_private_file(path: &Path) -> anyhow::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    restrict_file_mode(&mut options);
    drop(
        options
            .open(path)
            .with_context(|| format!("failed to create local acpc database {}", path.display()))?,
    );
    Ok(())
}

#[cfg(unix)]
pub fn restrict_dir_mode(builder: &mut DirBuilder) {
    use std::os::unix::fs::DirBuilderExt;

    builder.mode(0o700);
}

#[cfg(not(unix))]
pub fn restrict_dir_mode(_: &mut DirBuilder) {}

#[cfg(unix)]
pub fn restrict_file_mode(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;

    options.mode(0o600);
}

#[cfg(not(unix))]
pub fn restrict_file_mode(_: &mut OpenOptions) {}
