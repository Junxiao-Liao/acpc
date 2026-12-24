use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acpc_core::workspace_files::{
    WorkspaceFileIndex, scan_workspace_files, search_workspace_files,
};
use rust_i18n::t;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::strings::bridge;

fn workspace_index_cache() -> &'static tokio::sync::Mutex<
    BTreeMap<PathBuf, (Instant, Arc<WorkspaceFileIndex>)>,
> {
    static CACHE: OnceLock<
        tokio::sync::Mutex<BTreeMap<PathBuf, (Instant, Arc<WorkspaceFileIndex>)>>,
    > = OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::Mutex::new(BTreeMap::new()))
}

fn workspace_scan_locks() -> &'static tokio::sync::Mutex<
    BTreeMap<PathBuf, Arc<tokio::sync::Mutex<()>>>,
> {
    static LOCKS: OnceLock<
        tokio::sync::Mutex<BTreeMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    > = OnceLock::new();
    LOCKS.get_or_init(|| tokio::sync::Mutex::new(BTreeMap::new()))
}

async fn cached_workspace_index(root: &Path) -> Result<Arc<WorkspaceFileIndex>, String> {
    let root = tokio::fs::canonicalize(root)
        .await
        .map_err(|error| error.to_string())?;
    {
        let cache = workspace_index_cache().lock().await;
        if let Some((loaded_at, index)) = cache.get(&root)
            && loaded_at.elapsed().as_secs() < 30
        {
            return Ok(Arc::clone(index));
        }
    }
    let scan_lock = {
        let mut locks = workspace_scan_locks().lock().await;
        locks
            .entry(root.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };
    let _scan_guard = scan_lock.lock().await;
    {
        let cache = workspace_index_cache().lock().await;
        if let Some((loaded_at, index)) = cache.get(&root)
            && loaded_at.elapsed().as_secs() < 30
        {
            return Ok(Arc::clone(index));
        }
    }
    let cancellation = CancellationToken::new();
    let scan_cancellation = cancellation.clone();
    let scan_root = root.clone();
    let scan = tokio::task::spawn_blocking(move || {
        scan_workspace_files(&scan_root, &scan_cancellation)
    });
    let index = match tokio::time::timeout(Duration::from_secs(5), scan).await {
        Ok(Ok(Ok(index))) => index,
        Ok(Ok(Err(error))) => return Err(error.to_string()),
        Ok(Err(error)) => return Err(error.to_string()),
        Err(_) => {
            cancellation.cancel();
            return Err(t!(bridge::ERROR_FILE_SCAN_TIMEOUT).into_owned());
        }
    };
    let index = Arc::new(index);
    let mut cache = workspace_index_cache().lock().await;
    if cache.len() >= 8 && !cache.contains_key(&root)
        && let Some(oldest) = cache
            .iter()
            .max_by_key(|(_, (loaded_at, _))| loaded_at.elapsed())
            .map(|(path, _)| path.clone())
    {
        cache.remove(&oldest);
    }
    cache.insert(root, (Instant::now(), Arc::clone(&index)));
    Ok(index)
}

pub(crate) async fn workspace_files_payload(
    root: &Path,
    query: &str,
    limit: usize,
) -> Result<Value, String> {
    let index = cached_workspace_index(root).await?;
    let matches = search_workspace_files(&index, query, limit.clamp(1, 30));
    let files = matches
        .iter()
        .map(|entry| {
            json!({
                "path": entry.path.as_str(),
                "deprioritized": entry.deprioritized,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "files": files,
        "truncated": index.truncated,
        "visited": index.visited,
    }))
}

