use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::{read_text, relative_slash, walk_files};

const FRONTEND_PACKAGES: [&str; 2] = ["web", "desktop"];
const ENTRY_DIRECTORIES: [&str; 3] = ["assets", "public", "scripts"];
const ENTRY_SUFFIXES: [&str; 7] = ["html", "json", "ts", "js", "cjs", "mjs", "css"];
const MODULE_SUFFIXES: [&str; 4] = ["ts", "tsx", "js", "css"];
const IMPLIED_SUFFIXES: [&str; 3] = ["ts", "tsx", "js"];

pub(super) fn unreferenced_module_violations(root: &Path) -> Vec<String> {
    let literal =
        regex::Regex::new(r#"['"`]([^'"`\s?]+)(?:\?\w+)?['"`]"#).expect("string literal pattern");
    FRONTEND_PACKAGES
        .iter()
        .map(|name| root.join(name))
        .filter(|package| package.join("src").is_dir())
        .flat_map(|package| unreached_modules(&package, &literal))
        .map(|module| {
            format!(
                "{}: no page, configuration or reachable module refers to this file",
                relative_slash(root, &module)
            )
        })
        .collect()
}

fn unreached_modules(package: &Path, literal: &regex::Regex) -> BTreeSet<PathBuf> {
    let mut unreached = files_with_suffix(walk_files(&package.join("src")), &MODULE_SUFFIXES)
        .collect::<BTreeSet<_>>();
    let mut pending = entry_files(package);
    while let Some(file) = pending.pop() {
        for capture in literal.captures_iter(&read_text(&file)) {
            pending.extend(
                possible_modules(package, &file, &capture[1])
                    .into_iter()
                    .filter_map(|module| unreached.take(&module)),
            );
        }
    }
    unreached
}

fn entry_files(package: &Path) -> Vec<PathBuf> {
    let top_level = std::fs::read_dir(package)
        .expect("read frontend package")
        .map(|entry| entry.expect("read frontend package entry").path())
        .filter(|path| path.is_file());
    let nested = ENTRY_DIRECTORIES
        .iter()
        .map(|name| package.join(name))
        .filter(|directory| directory.is_dir())
        .flat_map(|directory| walk_files(&directory));
    files_with_suffix(top_level.chain(nested), &ENTRY_SUFFIXES).collect()
}

fn files_with_suffix<'a>(
    files: impl IntoIterator<Item = PathBuf> + 'a,
    suffixes: &'a [&str],
) -> impl Iterator<Item = PathBuf> + 'a {
    files.into_iter().filter(move |path| {
        path.extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffixes.contains(&suffix))
    })
}

fn possible_modules(package: &Path, file: &Path, reference: &str) -> Vec<PathBuf> {
    let from_package = package.join(reference.trim_start_matches('/'));
    let from_file = file.parent().map(|directory| directory.join(reference));
    std::iter::once(from_package)
        .chain(from_file)
        .map(|path| source_path(package, &path))
        .flat_map(|path| {
            let stem = match path.extension().and_then(|suffix| suffix.to_str()) {
                Some("js") => path.with_extension(""),
                _ => path.clone(),
            };
            let implied = [stem.clone(), stem.join("index")]
                .into_iter()
                .flat_map(|stem| {
                    IMPLIED_SUFFIXES
                        .map(|suffix| PathBuf::from(format!("{}.{suffix}", stem.to_string_lossy())))
                });
            std::iter::once(path).chain(implied).collect::<Vec<_>>()
        })
        .collect()
}

fn source_path(package: &Path, path: &Path) -> PathBuf {
    let normalized = path
        .components()
        .fold(PathBuf::new(), |mut normalized, component| {
            match component {
                Component::ParentDir => {
                    normalized.pop();
                }
                Component::CurDir => {}
                _ => normalized.push(component),
            }
            normalized
        });
    match normalized.strip_prefix(package.join("build")) {
        Ok(compiled) => package.join("src").join(compiled),
        Err(_) => normalized,
    }
}
