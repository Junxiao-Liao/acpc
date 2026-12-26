use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::workspace_files::{
    WorkspaceFileIndex, WorkspaceFileMatch, WorkspaceScanEnd, find_workspace_files,
    search_workspace_files,
};

const ANSWER_AFTER: Duration = Duration::from_secs(1);
const SCAN_AGAIN_AFTER: Duration = Duration::from_secs(30);
const UNUSED_AFTER: Duration = Duration::from_secs(60);
const REMEMBERED_FOLDERS: usize = 8;

#[derive(Clone, Default)]
pub struct WorkspaceFileScans {
    folders: Arc<Mutex<BTreeMap<PathBuf, FolderFiles>>>,
}

pub struct FoundWorkspaceFiles {
    pub matches: Vec<WorkspaceFileMatch>,
    pub truncated: bool,
    pub scanning: bool,
    pub visited: usize,
}

struct FolderFiles {
    known: watch::Sender<KnownFiles>,
    asked_at: watch::Sender<Instant>,
}

#[derive(Default)]
struct KnownFiles {
    complete: Option<(Instant, WorkspaceFileIndex)>,
    so_far: Option<WorkspaceFileIndex>,
}

impl WorkspaceFileScans {
    pub async fn search(&self, root: &Path, query: &str, limit: usize) -> FoundWorkspaceFiles {
        let mut known = self.scanned_files(root);
        let _ = timeout(ANSWER_AFTER, known.wait_for(|known| known.so_far.is_none())).await;
        known.borrow().search(query, limit)
    }

    fn scanned_files(&self, root: &Path) -> watch::Receiver<KnownFiles> {
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        if !folders.contains_key(root) {
            forget_the_longest_unused(&mut folders);
        }
        let folder = folders.entry(root.to_path_buf()).or_default();
        folder.asked_at.send_replace(Instant::now());
        if folder.known.send_if_modified(KnownFiles::start_scan) {
            let known = folder.known.clone();
            tokio::spawn(scan_folder(
                root.to_path_buf(),
                known,
                folder.asked_at.subscribe(),
            ));
        }
        folder.known.subscribe()
    }
}

impl Default for FolderFiles {
    fn default() -> Self {
        Self {
            known: watch::Sender::default(),
            asked_at: watch::Sender::new(Instant::now()),
        }
    }
}

impl KnownFiles {
    fn start_scan(&mut self) -> bool {
        let fresh = self
            .complete
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < SCAN_AGAIN_AFTER);
        let needed = !fresh && self.so_far.is_none();
        if needed {
            self.so_far = Some(WorkspaceFileIndex::default());
        }
        needed
    }

    fn end_scan(&mut self, end: Option<WorkspaceScanEnd>) {
        if let (Some(found), Some(end)) = (self.so_far.take(), end) {
            let index = WorkspaceFileIndex {
                entries: found.entries,
                truncated: end.truncated,
                visited: end.visited,
            };
            self.complete = Some((Instant::now(), index));
        }
    }

    fn search(&self, query: &str, limit: usize) -> FoundWorkspaceFiles {
        let nothing = WorkspaceFileIndex::default();
        let scanning = self.so_far.is_some();
        let index = self
            .complete
            .as_ref()
            .map(|(_, index)| index)
            .or(self.so_far.as_ref())
            .unwrap_or(&nothing);
        FoundWorkspaceFiles {
            matches: search_workspace_files(index, query, limit),
            truncated: scanning || index.truncated,
            scanning,
            visited: index.visited,
        }
    }
}

fn forget_the_longest_unused(folders: &mut BTreeMap<PathBuf, FolderFiles>) {
    if folders.len() < REMEMBERED_FOLDERS {
        return;
    }
    let longest_unused = folders
        .iter()
        .min_by_key(|(_, folder)| *folder.asked_at.borrow())
        .map(|(root, _)| root.clone());
    if let Some(root) = longest_unused {
        folders.remove(&root);
    }
}

async fn scan_folder(
    root: PathBuf,
    known: watch::Sender<KnownFiles>,
    asked_at: watch::Receiver<Instant>,
) {
    let cancellation = CancellationToken::new();
    let _cancelled_with_this_task = cancellation.clone().drop_guard();
    let found = known.clone();
    let scan_cancellation = cancellation.clone();
    let mut scan = tokio::task::spawn_blocking(move || {
        find_workspace_files(&root, &scan_cancellation, |entry| {
            found.send_if_modified(|known| {
                known.so_far.get_or_insert_default().entries.push(entry);
                false
            });
        })
    });
    let end = tokio::select! {
        end = &mut scan => end.ok().and_then(Result::ok),
        () = unused(asked_at) => {
            cancellation.cancel();
            let _ = scan.await;
            None
        }
    };
    known.send_modify(|known| known.end_scan(end));
}

async fn unused(mut asked_at: watch::Receiver<Instant>) {
    loop {
        let unused_at = *asked_at.borrow_and_update() + UNUSED_AFTER;
        if !matches!(timeout_at(unused_at, asked_at.changed()).await, Ok(Ok(()))) {
            return;
        }
    }
}
