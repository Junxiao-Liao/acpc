use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acpc_core::private_fs::{create_private_dir_all, remove_locked_dir_all, write_private_file};
use uuid::Uuid;

use super::owner;

pub(super) struct AgentFolder(PathBuf);

impl AgentFolder {
    pub(super) fn create(
        temporary: &Path,
        home_files: &BTreeMap<String, Vec<u8>>,
    ) -> anyhow::Result<Self> {
        let owner = owner::this_process().replace(':', "-");
        let folder = Self(temporary.join(format!("{owner}-{}", Uuid::new_v4().simple())));
        create_private_dir_all(&folder.workspace())?;
        create_private_dir_all(&folder.home())?;
        for (path, content) in home_files {
            let path = folder.home().join(path);
            if let Some(parent) = path.parent() {
                create_private_dir_all(parent)?;
            }
            write_private_file(&path, content)?;
        }
        Ok(folder)
    }

    pub(super) fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    pub(super) fn workspace(&self) -> PathBuf {
        self.0.join("workspace")
    }
}

impl AgentFolder {
    pub(super) fn read_home_files(&self, paths: &[String]) -> BTreeMap<String, Vec<u8>> {
        let read = |path: &String| {
            let file = self.home().join(path);
            let is_file = std::fs::symlink_metadata(&file).is_ok_and(|it| it.is_file());
            is_file.then(|| Some((path.clone(), std::fs::read(file).ok()?)))?
        };
        paths.iter().filter_map(read).collect()
    }
}

impl Drop for AgentFolder {
    fn drop(&mut self) {
        let _ = remove_locked_dir_all(&self.0);
    }
}

pub(super) fn remove_left_over(temporary: &Path) {
    let entries = std::fs::read_dir(temporary);
    for entry in entries.into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_used = name
            .rsplit_once('-')
            .is_some_and(|(owner, _)| owner::is_alive(&owner.replacen('-', ":", 1)));
        if !is_used {
            let _ = remove_locked_dir_all(&entry.path());
        }
    }
}
