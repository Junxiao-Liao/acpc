use std::io;
use std::path::{Path, PathBuf};

pub async fn real_path(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = tokio::fs::canonicalize(path).await?;
    Ok(dunce::simplified(&path).to_path_buf())
}
