mod boundaries;
mod files;
mod frontend_modules;
mod locales;

use std::path::{Path, PathBuf};

pub(crate) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

pub(crate) fn repository_static_rule_violations(root: &Path) -> Vec<String> {
    files::structural_rule_violations(root)
        .into_iter()
        .chain(boundaries::boundary_rule_violations(root))
        .chain(e2e_metadata_violations(root))
        .chain(locales::locale_rule_violations(root))
        .chain(frontend_modules::unreferenced_module_violations(root))
        .collect()
}

fn e2e_metadata_violations(root: &Path) -> Vec<String> {
    let manifest = root.join("e2e").join("Cargo.toml");
    let text = read_text(&manifest);
    let mut violations = Vec::new();
    if !text
        .lines()
        .any(|line| line.trim() == "version = \"0.0.0\"")
    {
        violations.push("e2e/Cargo.toml: acpc-e2e must stay version 0.0.0".to_owned());
    }
    if !text.lines().any(|line| line.trim() == "publish = false") {
        violations.push("e2e/Cargo.toml: acpc-e2e must remain unpublished".to_owned());
    }
    violations
}

pub(crate) fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read source directory") {
            let path = entry.expect("read directory entry").path();
            if path.is_dir() {
                if !excluded_directory(&path) {
                    pending.push(path);
                }
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn excluded_directory(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                ".git"
                    | "target"
                    | "node_modules"
                    | "dist"
                    | "build"
                    | "release-dist"
                    | "test-results"
                    | "playwright-report"
            )
        })
}

pub(crate) fn join_relative(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

pub(crate) fn relative_slash(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn has_component(path: &Path, name: &str) -> bool {
    path.components()
        .any(|component| component.as_os_str() == std::ffi::OsStr::new(name))
}

pub(crate) fn read_text(path: &Path) -> String {
    std::fs::read_to_string(path).expect("read repository file")
}
