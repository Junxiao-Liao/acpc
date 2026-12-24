use std::path::{Path, PathBuf};

use anyhow::Context;

pub use crate::private_fs::{restrict_dir_mode, restrict_file_mode};

pub fn prepare_database_path(data_dir: &Path, file_name: &str) -> anyhow::Result<PathBuf> {
    crate::private_fs::create_private_dir_all(data_dir).with_context(|| {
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
    drop(
        crate::private_fs::create_private_file(path)
            .with_context(|| format!("failed to create local acpc database {}", path.display()))?,
    );
    Ok(())
}
