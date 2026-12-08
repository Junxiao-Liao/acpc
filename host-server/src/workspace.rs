use std::path::{Component, Path, PathBuf};

pub async fn workspace_path(root: &Path, workspace: &str) -> Option<PathBuf> {
    if workspace.is_empty() {
        return None;
    }
    let selected = Path::new(workspace);
    if selected.is_absolute() {
        return None;
    }
    if selected.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    let candidate = if workspace == "." {
        root.to_path_buf()
    } else {
        root.join(selected)
    };
    let canonical_root = tokio::fs::canonicalize(root).await.ok()?;
    let canonical = tokio::fs::canonicalize(candidate).await.ok()?;
    let metadata = tokio::fs::metadata(&canonical).await.ok()?;
    if !metadata.is_dir() || !canonical.starts_with(&canonical_root) {
        return None;
    }
    Some(canonical)
}
