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

#[test]
fn repository_static_rules_hold() {
    let root = workspace_root();
    let violations = rust_rule_violations(&root)
        .into_iter()
        .chain(frontend_rule_violations(&root))
        .chain(e2e_metadata_violations(&root))
        .collect::<Vec<_>>();
    assert!(
        violations.is_empty(),
        "code rule violations:\n{}",
        violations.join("\n")
    );
}
