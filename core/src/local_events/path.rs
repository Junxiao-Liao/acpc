use std::fs::{DirBuilder, OpenOptions};
use std::path::{Path, PathBuf};

use anyhow::Context;

pub(super) fn prepare_database_path(data_dir: &Path) -> anyhow::Result<PathBuf> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    restrict_modes(&mut builder, &mut options);
    builder.create(data_dir).with_context(|| {
        format!(
            "failed to create local event directory {}",
            data_dir.display()
        )
    })?;
    let database_path = data_dir.join("events.sqlite3");
    drop(options.open(&database_path).with_context(|| {
        format!(
            "failed to create local event database {}",
            database_path.display()
        )
    })?);
    Ok(database_path)
}

#[cfg(unix)]
pub(super) fn restrict_modes(builder: &mut DirBuilder, options: &mut OpenOptions) {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    builder.mode(0o700);
    options.mode(0o600);
}

#[cfg(not(unix))]
pub(super) fn restrict_modes(_: &mut DirBuilder, _: &mut OpenOptions) {}
