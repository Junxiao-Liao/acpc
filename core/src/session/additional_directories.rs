use std::path::Path;

use rust_i18n::t;

use super::strings::{ADDITIONAL_DIRECTORIES_MISSING, ADDITIONAL_DIRECTORIES_UNSUPPORTED};
use crate::registry::Registry;

#[derive(Default)]
pub(crate) struct AdditionalDirectories {
    found: Vec<String>,
    missing: Vec<String>,
}

impl AdditionalDirectories {
    pub(crate) async fn of(registry: &Registry, local_cwd: &Path) -> Self {
        let mut directories = Self::default();
        for configured in &registry.additional_directories {
            match existing_directory(&local_cwd.join(configured)).await {
                Some(directory) => directories.found.push(directory),
                None => directories.missing.push(configured.clone()),
            }
        }
        directories
    }

    pub(crate) fn found(&self) -> &[String] {
        &self.found
    }

    pub(crate) fn notice(&self, harness_takes_them: bool) -> Option<String> {
        let (notice, folders) = if harness_takes_them {
            (ADDITIONAL_DIRECTORIES_MISSING, self.missing.clone())
        } else {
            let all = [self.found.as_slice(), self.missing.as_slice()].concat();
            (ADDITIONAL_DIRECTORIES_UNSUPPORTED, all)
        };
        (!folders.is_empty()).then(|| t!(notice, folders = folders.join(", ")).into_owned())
    }
}

async fn existing_directory(path: &Path) -> Option<String> {
    let path = crate::real_path::real_path(path).await.ok()?;
    let is_directory = tokio::fs::metadata(&path).await.ok()?.is_dir();
    path.to_str().filter(|_| is_directory).map(str::to_owned)
}
