use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const MAX_SOURCE_LINES: usize = 620;
const RUST_CRATES: [&str; 5] = ["protocol", "core", "tui", "host-server", "e2e"];
const FRONTEND_SUFFIXES: [&str; 4] = ["ts", "tsx", "cjs", "js"];
const FRONTEND_EXCLUDED: [&str; 3] = ["checks", "dist", "node_modules"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn rust_rule_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for crate_name in RUST_CRATES {
        let src = root.join(crate_name).join("src");
        if !src.exists() {
            violations.push(format!("{}: missing source directory", src.display()));
            continue;
        }
        for entry in walk_files(&src) {
            if entry.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&entry).expect("read Rust source");
            let lines: Vec<&str> = text.lines().collect();
            let relative = entry.strip_prefix(root).unwrap_or(&entry);
            if lines.len() > MAX_SOURCE_LINES {
                violations.push(format!(
                    "{}: {} lines exceeds {MAX_SOURCE_LINES}",
                    relative.display(),
                    lines.len()
                ));
            }
            for (index, line) in lines.iter().enumerate() {
                let stripped = line.trim_start();
                if stripped.starts_with("//") || stripped.starts_with("/*") {
                    violations.push(format!(
                        "{}:{}: Rust comment forbidden",
                        relative.display(),
                        index + 1
                    ));
                }
                if stripped.contains("#[cfg(test)]") || stripped.contains("#[test]") {
                    violations.push(format!(
                        "{}:{}: unit test forbidden outside e2e/tests",
                        relative.display(),
                        index + 1
                    ));
                }
            }
        }
    }
    violations
}

fn frontend_rule_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for folder in [
        root.join("web").join("src"),
        root.join("desktop").to_path_buf(),
    ] {
        if !folder.exists() {
            continue;
        }
        for entry in walk_files(&folder) {
            let suffix = entry
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if !FRONTEND_SUFFIXES.contains(&suffix) {
                continue;
            }
            if entry.components().any(|component| {
                FRONTEND_EXCLUDED.contains(&component.as_os_str().to_string_lossy().as_ref())
            }) {
                continue;
            }
            let lines = std::fs::read_to_string(&entry)
                .expect("read frontend source")
                .lines()
                .count();
            if lines > MAX_SOURCE_LINES {
                violations.push(format!(
                    "{}: {lines} lines exceeds {MAX_SOURCE_LINES}",
                    entry.strip_prefix(root).unwrap_or(&entry).display()
                ));
            }
        }
    }
    violations
}

fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read source directory") {
            let path = entry.expect("read directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn e2e_layout_violations(root: &Path) -> Vec<String> {
    let tests = root.join("e2e").join("tests");
    let domains = ["disk", "host", "hosted", "orchestration", "session", "tui"];
    let mut violations = Vec::new();
    for entry in std::fs::read_dir(&tests).expect("read e2e tests") {
        let entry = entry.expect("read e2e test entry");
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_file() {
            if name != "code_rules.rs" {
                violations.push(format!(
                    "{}: flat integration test target forbidden",
                    path.strip_prefix(root).unwrap_or(&path).display()
                ));
            }
        } else if path.is_dir() {
            if !domains.iter().any(|domain| *domain == name.as_str()) {
                violations.push(format!(
                    "{}: unexpected e2e feature directory",
                    path.strip_prefix(root).unwrap_or(&path).display()
                ));
            }
            if !path.join("main.rs").is_file() {
                violations.push(format!(
                    "{}: feature directory lacks main.rs",
                    path.strip_prefix(root).unwrap_or(&path).display()
                ));
            }
        }
    }
    for path in walk_files(&tests) {
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let text = std::fs::read_to_string(&path).expect("read e2e test source");
        let lines = text.lines().count();
        if lines > MAX_SOURCE_LINES {
            violations.push(format!(
                "{}: {lines} lines exceeds {MAX_SOURCE_LINES}",
                relative.display()
            ));
        }
        for (index, line) in text.lines().enumerate() {
            let stripped = line.trim_start();
            if stripped.starts_with("//") || stripped.starts_with("/*") {
                violations.push(format!(
                    "{}:{}: Rust comment forbidden",
                    relative.display(),
                    index + 1
                ));
            }
            if stripped.contains("#[cfg(test)]") {
                violations.push(format!(
                    "{}:{}: unit test module forbidden",
                    relative.display(),
                    index + 1
                ));
            }
        }
    }
    violations
}

fn e2e_metadata_violations(root: &Path) -> Vec<String> {
    let manifest = root.join("e2e").join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest).expect("read e2e manifest");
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

fn is_strings_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "strings.rs" || name.ends_with("_strings.rs"))
        || path.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new("strings"))
}

fn locale_rule_violations(root: &Path) -> Vec<String> {
    let constants = regex::Regex::new(
        r#"\bpub(?:\((?:crate|super)\))?\s+const\s+([A-Z0-9_]+)\s*:\s*&str\s*=\s*"([^"]+)""#,
    )
    .expect("strings constant pattern");
    let mut violations = Vec::new();
    for package in ["protocol", "core", "tui", "host-server"] {
        let crate_dir = root.join(package);
        let locales = crate_dir.join("locales/en");
        if !locales.is_dir() {
            continue;
        }
        let mut definitions = BTreeMap::new();
        for path in walk_files(&locales) {
            if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let relative = path.strip_prefix(root).expect("workspace locale");
            if !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".en.toml"))
            {
                violations.push(format!("{}: expected <domain>.en.toml", relative.display()));
            }
            let text = std::fs::read_to_string(&path).expect("read locale");
            let table = text.parse::<toml::Table>().unwrap_or_else(|error| {
                panic!("{}: invalid locale TOML: {error}", relative.display())
            });
            for (key, _) in table.into_iter().filter(|(key, _)| !key.starts_with('_')) {
                if let Some(previous) = definitions.insert(key.clone(), relative.to_owned()) {
                    violations.push(format!(
                        "{}: duplicate locale key {key:?}, first declared in {}",
                        relative.display(),
                        previous.display()
                    ));
                }
            }
        }
        let mut key_names = BTreeMap::<String, BTreeSet<String>>::new();
        let mut references = BTreeSet::new();
        for path in walk_files(&crate_dir.join("src")) {
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source");
            if is_strings_file(&path) {
                for capture in constants.captures_iter(&text) {
                    let (_, [name, key]) = capture.extract();
                    if !definitions.contains_key(key) {
                        violations.push(format!(
                            "{}: {name} references missing locale key {key:?}",
                            path.strip_prefix(root).expect("workspace source").display()
                        ));
                    }
                    key_names
                        .entry(key.to_owned())
                        .or_default()
                        .insert(name.to_owned());
                }
            } else {
                references.extend(
                    text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                        .filter(|token| {
                            !token.is_empty()
                                && token.bytes().all(|ch| {
                                    ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == b'_'
                                })
                        })
                        .map(str::to_owned),
                );
            }
        }
        for (key, path) in definitions {
            if !key_names
                .get(&key)
                .is_some_and(|names| names.iter().any(|name| references.contains(name)))
            {
                violations.push(format!(
                    "{}: locale key {key:?} has no referenced strings constant",
                    path.display()
                ));
            }
        }
    }
    violations
}

#[test]
fn repository_static_rules_hold() {
    let root = workspace_root();
    let violations = rust_rule_violations(&root)
        .into_iter()
        .chain(frontend_rule_violations(&root))
        .chain(e2e_layout_violations(&root))
        .chain(e2e_metadata_violations(&root))
        .chain(locale_rule_violations(&root))
        .collect::<Vec<_>>();
    assert!(
        violations.is_empty(),
        "code rule violations:\n{}",
        violations.join("\n")
    );
}
