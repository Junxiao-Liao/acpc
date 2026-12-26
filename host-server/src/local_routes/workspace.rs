use std::path::{Component, Path, PathBuf};

pub(crate) async fn workspace_path(root: &Path, workspace: &str) -> Option<PathBuf> {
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
    let canonical_root = acpc_core::real_path::real_path(root).await.ok()?;
    let canonical = acpc_core::real_path::real_path(candidate).await.ok()?;
    let metadata = tokio::fs::metadata(&canonical).await.ok()?;
    if !metadata.is_dir() || !canonical.starts_with(&canonical_root) {
        return None;
    }
    Some(canonical)
}

pub(crate) async fn stored_workspace_path(root: &Path, stored: &str) -> Option<PathBuf> {
    let canonical_root = acpc_core::real_path::real_path(root).await.ok()?;
    let stored = acpc_core::real_path::real_path(stored).await.ok()?;
    let relative = stored.strip_prefix(&canonical_root).ok()?;
    let relative = if relative.as_os_str().is_empty() {
        "."
    } else {
        relative.to_str()?
    };
    workspace_path(&canonical_root, relative).await
}
