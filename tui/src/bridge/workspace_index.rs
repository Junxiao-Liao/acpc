use std::path::Path;
use std::sync::OnceLock;

use acpc_core::workspace_file_scans::WorkspaceFileScans;
use serde_json::{Value, json};

pub(crate) async fn workspace_files_payload(root: &Path, query: &str, limit: usize) -> Value {
    static SCANS: OnceLock<WorkspaceFileScans> = OnceLock::new();
    let scans = SCANS.get_or_init(WorkspaceFileScans::default);
    let found = scans.search(root, query, limit.clamp(1, 100)).await;
    let files = found
        .matches
        .iter()
        .map(|entry| {
            json!({
                "path": entry.path.as_str(),
                "deprioritized": entry.deprioritized,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "files": files,
        "truncated": found.truncated,
        "scanning": found.scanning,
        "visited": found.visited,
    })
}
