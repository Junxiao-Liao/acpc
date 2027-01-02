use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{has_component, join_relative, read_text, relative_slash, walk_files};

const PRODUCT_SOURCE_ROOTS: [&str; 4] = ["protocol/src", "core/src", "tui/src", "host-server/src"];
const E2E_SOURCE_ROOTS: [&str; 2] = ["e2e/src", "e2e/tests"];
const RAW_SQL_ALLOWED_PREFIXES: [&str; 3] = [
    "core/src/db/",
    "core/src/local_events/",
    "host-server/src/cloud_catalog/",
];
const MANIFEST_MEMBERS: [&str; 5] = ["protocol", "core", "tui", "host-server", "e2e"];

struct SourceFile {
    relative: String,
    text: String,
}

pub(super) fn boundary_rule_violations(root: &Path) -> Vec<String> {
    let production = collect_sources(root, &PRODUCT_SOURCE_ROOTS);
    let end_to_end = collect_sources(root, &E2E_SOURCE_ROOTS);
    let mut violations = Vec::new();
    violations.extend(raw_sql_violations(&production));
    violations.extend(fixed_pause_violations(&end_to_end));
    violations.extend(debug_hook_violations(&production));
    violations.extend(error_classifier_violations(&production));
    violations.extend(protocol_purity_violations(root, &production));
    violations.extend(dependency_hygiene_violations(root));
    violations.extend(cross_platform_control_violations(&production, &end_to_end));
    violations.extend(desktop_control_violations(root));
    violations.extend(disk_safety_violations(root, &production));
    violations
}

fn collect_sources(root: &Path, source_roots: &[&str]) -> Vec<SourceFile> {
    let mut sources = Vec::new();
    for source_root in source_roots {
        let directory = join_relative(root, source_root);
        if !directory.exists() {
            continue;
        }
        for entry in walk_files(&directory) {
            if entry.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            sources.push(SourceFile {
                relative: relative_slash(root, &entry),
                text: read_text(&entry),
            });
        }
    }
    sources
}

fn raw_sql_violations(sources: &[SourceFile]) -> Vec<String> {
    let mut violations = Vec::new();
    for source in sources {
        let uses_raw_sql = source.text.contains("toasty::sql::query")
            || source.text.contains("toasty::sql::statement");
        let allowed = RAW_SQL_ALLOWED_PREFIXES
            .iter()
            .any(|prefix| source.relative.starts_with(prefix));
        if uses_raw_sql && !allowed {
            violations.push(format!(
                "{}: raw SQL is outside the audited storage allowlist",
                source.relative
            ));
        }
    }
    violations
}

fn fixed_pause_violations(end_to_end: &[SourceFile]) -> Vec<String> {
    let pause = regex::Regex::new(r"\b(?:settle|sleep|sleep_until)\(").expect("pause pattern");
    end_to_end
        .iter()
        .filter(|source| source.relative.starts_with("e2e/tests/tui/"))
        .flat_map(|source| {
            source
                .text
                .lines()
                .enumerate()
                .filter(|(_, line)| pause.is_match(line))
                .map(|(index, _)| {
                    format!(
                        "{}:{}: wait for the wanted state instead of a fixed time",
                        source.relative,
                        index + 1
                    )
                })
        })
        .collect()
}

fn debug_hook_violations(sources: &[SourceFile]) -> Vec<String> {
    let pattern = regex::Regex::new(r"\bACPC_(?:BATCH_TRACE|E2E|TEST)[A-Z0-9_]*\b")
        .expect("debug hook pattern");
    let mut violations = Vec::new();
    for source in sources {
        for (index, line) in source.text.lines().enumerate() {
            if pattern.is_match(line) {
                violations.push(format!(
                    "{}:{}: production test/debug environment hook forbidden",
                    source.relative,
                    index + 1
                ));
            }
        }
    }
    violations
}

fn error_classifier_violations(sources: &[SourceFile]) -> Vec<String> {
    let mut violations = Vec::new();
    for source in sources {
        let scoped = source.relative.starts_with("core/src/live_session/")
            || source.relative.starts_with("core/src/orchestration/");
        if !scoped {
            continue;
        }
        for (index, line) in source.text.lines().enumerate() {
            if line.contains(".to_string().contains(") {
                violations.push(format!(
                    "{}:{}: English-substring error classifiers are forbidden",
                    source.relative,
                    index + 1
                ));
            }
        }
    }
    violations
}

fn protocol_purity_violations(root: &Path, sources: &[SourceFile]) -> Vec<String> {
    let forbidden_tokens = [
        "std::fs", "std::net", "tokio::", "reqwest", "axum", "rusqlite", "toasty",
    ];
    let mut violations = Vec::new();
    for source in sources
        .iter()
        .filter(|source| source.relative.starts_with("protocol/src/"))
    {
        for token in forbidden_tokens {
            if source.text.contains(token) {
                violations.push(format!(
                    "{}: protocol must stay free of I/O, DB, and HTTP dependency {token}",
                    source.relative
                ));
            }
        }
    }
    let manifest_path = root.join("protocol").join("Cargo.toml");
    let manifest = read_text(&manifest_path);
    for dependency in dependency_names(&manifest) {
        if matches!(
            dependency.as_str(),
            "tokio" | "reqwest" | "axum" | "rusqlite" | "toasty" | "toasty-core" | "dirs"
        ) {
            violations.push(format!(
                "protocol/Cargo.toml: impure protocol dependency {dependency}"
            ));
        }
    }
    violations
}

fn dependency_hygiene_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    let ring_pattern = regex::Regex::new(r"\bring\b").expect("ring dependency pattern");
    let mut manifests = vec![read_text(&root.join("Cargo.toml"))];
    for member in MANIFEST_MEMBERS {
        let manifest_path = root.join(member).join("Cargo.toml");
        if manifest_path.exists() {
            manifests.push(read_text(&manifest_path));
        }
    }
    let uses_ring = manifests
        .iter()
        .any(|manifest| ring_pattern.is_match(manifest));
    let uses_aws_lc = manifests
        .iter()
        .any(|manifest| manifest.contains("aws_lc_rs") || manifest.contains("aws-lc-rs"));
    if uses_ring && uses_aws_lc {
        violations.push(
            "Cargo.toml: production TLS crypto must use aws-lc-rs without a duplicate ring backend"
                .to_owned(),
        );
    }
    let mut consumers = BTreeMap::<String, BTreeSet<String>>::new();
    for member in MANIFEST_MEMBERS {
        let manifest_path = root.join(member).join("Cargo.toml");
        if !manifest_path.exists() {
            continue;
        }
        for dependency in nonworkspace_dependencies(&read_text(&manifest_path)) {
            consumers
                .entry(dependency)
                .or_default()
                .insert(member.to_owned());
        }
    }
    for (dependency, members) in consumers {
        if members.len() > 1 {
            violations.push(format!(
                "dependency {dependency}: used by {} without workspace dependency centralization",
                members.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    violations
}

fn dependency_names(manifest: &str) -> BTreeSet<String> {
    manifest_dependency_names(manifest, false)
}

fn nonworkspace_dependencies(manifest: &str) -> BTreeSet<String> {
    manifest_dependency_names(manifest, true)
}

fn manifest_dependency_names(manifest: &str, nonworkspace_only: bool) -> BTreeSet<String> {
    let mut dependencies = BTreeSet::new();
    let Ok(value) = toml::from_str::<toml::Value>(manifest) else {
        return dependencies;
    };
    collect_dependency_names(
        value.get("dependencies"),
        nonworkspace_only,
        &mut dependencies,
    );
    collect_dependency_names(
        value.get("dev-dependencies"),
        nonworkspace_only,
        &mut dependencies,
    );
    collect_dependency_names(
        value.get("build-dependencies"),
        nonworkspace_only,
        &mut dependencies,
    );
    if let Some(targets) = value.get("target").and_then(|target| target.as_table()) {
        for target in targets.values() {
            collect_dependency_names(
                target.get("dependencies"),
                nonworkspace_only,
                &mut dependencies,
            );
            collect_dependency_names(
                target.get("dev-dependencies"),
                nonworkspace_only,
                &mut dependencies,
            );
            collect_dependency_names(
                target.get("build-dependencies"),
                nonworkspace_only,
                &mut dependencies,
            );
        }
    }
    dependencies
}

fn collect_dependency_names(
    table: Option<&toml::Value>,
    nonworkspace_only: bool,
    dependencies: &mut BTreeSet<String>,
) {
    let Some(entries) = table.and_then(|value| value.as_table()) else {
        return;
    };
    for (name, value) in entries {
        let workspace = value
            .as_table()
            .and_then(|dependency| dependency.get("workspace"))
            .and_then(toml::Value::as_bool)
            == Some(true);
        if !nonworkspace_only || !workspace {
            dependencies.insert(name.clone());
        }
    }
}

fn cross_platform_control_violations(
    production: &[SourceFile],
    end_to_end: &[SourceFile],
) -> Vec<String> {
    let command_pattern = regex::Regex::new(
        r#"(?:std::process::|tokio::process::)?Command::new\(\s*"(?:tar|powershell|cmd|pbcopy|xclip|xsel|wl-copy|taskkill|kill|pkill)""#,
    )
    .expect("platform command pattern");
    let mut violations = Vec::new();
    let nix_pattern = regex::Regex::new(r"\bnix::").expect("nix platform pattern");
    for source in production {
        if nix_pattern.is_match(&source.text) {
            violations.push(format!(
                "{}: nix platform control is forbidden in production crates",
                source.relative
            ));
        }
        let private_fs_allowed = source.relative.ends_with("private_fs.rs")
            || source.relative == "host-server/src/hosted_runtime/workspace.rs";
        if source.text.contains("std::os::unix::fs") && !private_fs_allowed {
            violations.push(format!(
                "{}: Unix filesystem mode control belongs in the single private-fs boundary",
                source.relative
            ));
        }
        violations.extend(platform_command_violations(source, &command_pattern));
    }
    for source in end_to_end {
        if source.relative == "e2e/tests/tui/cli_progress/install_scripts.rs" {
            continue;
        }
        violations.extend(platform_command_violations(source, &command_pattern));
    }
    violations
}

fn platform_command_violations(source: &SourceFile, command_pattern: &regex::Regex) -> Vec<String> {
    source
        .text
        .lines()
        .enumerate()
        .filter(|(_, line)| command_pattern.is_match(line))
        .map(|(index, _)| {
            format!(
                "{}:{}: hand-rolled platform command control is forbidden",
                source.relative,
                index + 1
            )
        })
        .collect()
}

fn desktop_control_violations(root: &Path) -> Vec<String> {
    let desktop = root.join("desktop");
    let mut violations = Vec::new();
    if !desktop.exists() {
        return violations;
    }
    for entry in walk_files(&desktop) {
        let suffix = entry
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if !matches!(suffix, "ts" | "tsx" | "js" | "cjs") || has_component(&entry, "checks") {
            continue;
        }
        let relative = relative_slash(root, &entry);
        let resolver =
            relative.contains("binary_resolver") || relative.contains("host_binary_resolver");
        let text = read_text(&entry);
        if text.contains("acpc-linux-") && !resolver {
            violations.push(format!(
                "{relative}: hardcoded Linux artifact paths belong in the desktop binary resolver"
            ));
        }
        let binary_platform_check = text.contains("process.platform")
            && (text.contains("acpc-host") || text.contains(".exe") || text.contains("binary"))
            && relative != "desktop/scripts/build_installer.ts";
        if binary_platform_check && !resolver {
            violations.push(format!(
                "{relative}: repeated platform binary suffix logic belongs in the desktop binary resolver"
            ));
        }
    }
    violations
}

fn disk_safety_violations(root: &Path, production: &[SourceFile]) -> Vec<String> {
    let write_pattern = regex::Regex::new(
        r"(?:std|tokio)::fs::(?:write|OpenOptions|File::create)|\b(?:OpenOptions::new|File::create)\(",
    )
    .expect("filesystem write pattern");
    let flush_pattern = regex::Regex::new(r"\b(?:self\.)?file\.flush\(\)|\.sync_all\(")
        .expect("filesystem flush pattern");
    let mut violations = Vec::new();
    for source in production {
        let allowed = write_boundary_allowed(&source.relative);
        if !allowed {
            violations.extend(matching_line_violations(
                source,
                &write_pattern,
                "direct filesystem writes must use an approved bounded write boundary",
            ));
            violations.extend(matching_line_violations(
                source,
                &flush_pattern,
                "unmanaged file flush/sync outside a write boundary is forbidden",
            ));
        }
        if source.text.contains("std::env::temp_dir()")
            && !source.text.contains("tempfile::TempDir")
            && source.relative != "core/src/orchestration/lifecycle/temp_artifacts.rs"
        {
            violations.push(format!(
                "{}: unmanaged temp-dir creation must use the registered orphan-swept boundary",
                source.relative
            ));
        }
    }
    violations.extend(sqlite_hygiene_violations(root));
    violations
}

fn write_boundary_allowed(relative: &str) -> bool {
    relative == "core/src/private_fs.rs"
        || relative.starts_with("core/src/db/")
        || relative.starts_with("core/src/local_events/")
        || relative.starts_with("host-server/src/hosted_runtime/")
        || relative.ends_with("core/src/diagnostics/sink.rs")
        || relative.ends_with("core/src/diagnostics/wire.rs")
        || relative.ends_with("/self_update.rs")
        || relative == "tui/src/update/release.rs"
        || relative == "tui/src/export_file.rs"
        || relative.ends_with("/bridge_token.rs")
}

fn matching_line_violations(
    source: &SourceFile,
    pattern: &regex::Regex,
    message: &str,
) -> Vec<String> {
    source
        .text
        .lines()
        .enumerate()
        .filter(|(_, line)| pattern.is_match(line))
        .map(|(index, _)| format!("{}:{}: {message}", source.relative, index + 1))
        .collect()
}

fn sqlite_hygiene_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    let driver_path = join_relative(root, "core/src/db/driver.rs");
    if !driver_path.exists() {
        violations.push("core/src/db/driver.rs: missing central SQLite driver".to_owned());
    } else {
        let driver = read_text(&driver_path);
        for pragma in ["journal_size_limit", "wal_autocheckpoint"] {
            if !driver.contains(pragma) {
                violations.push(format!(
                    "core/src/db/driver.rs: SQLite connections must configure {pragma}"
                ));
            }
        }
    }
    for relative in [
        "core/src/local_events/database/mod.rs",
        "host-server/src/cloud_catalog/store/mod.rs",
    ] {
        let path = join_relative(root, relative);
        if path.exists() && !read_text(&path).contains("wal_checkpoint") {
            violations.push(format!(
                "{relative}: clean shutdown paths must checkpoint the SQLite WAL"
            ));
        }
    }
    violations
}
