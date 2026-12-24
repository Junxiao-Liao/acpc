use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{has_component, join_relative, read_text, relative_slash, walk_files};

const MAX_PRODUCT_SOURCE_LINES: usize = 500;
const MAX_E2E_SOURCE_LINES: usize = 600;
const MAX_FRONTEND_SOURCE_LINES: usize = 350;
const MAX_DIRECTORY_SOURCE_FILES: usize = 18;
const PRODUCT_CRATES: [&str; 4] = ["protocol", "core", "tui", "host-server"];
const GENERIC_MODULE_NAMES: [&str; 7] = [
    "util", "utils", "helper", "helpers", "common", "misc", "shared",
];
const FRONTEND_SUFFIXES: [&str; 4] = ["ts", "tsx", "cjs", "js"];
const SOURCE_SUFFIXES: [&str; 5] = ["rs", "ts", "tsx", "cjs", "js"];

pub(super) fn structural_rule_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for crate_name in PRODUCT_CRATES {
        let source = root.join(crate_name).join("src");
        if !source.exists() {
            violations.push(format!("{}: missing source directory", source.display()));
            continue;
        }
        violations.extend(rust_file_violations(
            root,
            &source,
            MAX_PRODUCT_SOURCE_LINES,
            true,
            false,
        ));
    }
    for (relative, tests_allowed) in [("e2e/src", false), ("e2e/tests", true)] {
        let source = join_relative(root, relative);
        if !source.exists() {
            violations.push(format!("{}: missing source directory", source.display()));
            continue;
        }
        violations.extend(rust_file_violations(
            root,
            &source,
            MAX_E2E_SOURCE_LINES,
            false,
            tests_allowed,
        ));
    }
    violations.extend(frontend_file_violations(root));
    violations.extend(directory_file_count_violations(root));
    violations.extend(e2e_layout_violations(root));
    violations.extend(python_and_checks_violations(root));
    violations
}

fn e2e_layout_violations(root: &Path) -> Vec<String> {
    let tests = root.join("e2e").join("tests");
    if !tests.is_dir() {
        return Vec::new();
    }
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
                    relative_slash(root, &path)
                ));
            }
        } else if path.is_dir() {
            if name == "static_rules" {
                if !path.join("mod.rs").is_file() {
                    violations.push(format!(
                        "{}: static rules support directory lacks mod.rs",
                        relative_slash(root, &path)
                    ));
                }
                continue;
            }
            if !domains.contains(&name.as_str()) {
                violations.push(format!(
                    "{}: unexpected e2e feature directory",
                    relative_slash(root, &path)
                ));
            }
            if !path.join("main.rs").is_file() {
                violations.push(format!(
                    "{}: feature directory lacks main.rs",
                    relative_slash(root, &path)
                ));
            }
        }
    }
    violations
}

fn rust_file_violations(
    root: &Path,
    source: &Path,
    maximum_lines: usize,
    product: bool,
    tests_allowed: bool,
) -> Vec<String> {
    let clippy_allow = regex::Regex::new(
        r"#\s*\[\s*allow\s*\(\s*clippy::(?:too_many_arguments|too_many_lines|cognitive_complexity|unwrap_used|expect_used)\s*\)\s*\]",
    )
    .expect("clippy allow pattern");
    let mut violations = Vec::new();
    for entry in walk_files(source) {
        if entry.extension().and_then(|value| value.to_str()) != Some("rs") {
            continue;
        }
        let text = read_text(&entry);
        let relative = relative_slash(root, &entry);
        let line_count = text.lines().count();
        if line_count > maximum_lines {
            violations.push(format!(
                "{relative}: {line_count} lines exceeds {maximum_lines}"
            ));
        }
        if product && generic_bucket_path(&entry) {
            violations.push(format!(
                "{relative}: generic bucket module names are forbidden"
            ));
        }
        let masked = mask_rust(&text);
        for (line, column) in &masked.comments {
            violations.push(format!(
                "{relative}:{line}:{column}: Rust comment forbidden"
            ));
        }
        scan_rust_attributes(
            &relative,
            &masked.text,
            product,
            tests_allowed,
            &clippy_allow,
            &mut violations,
        );
    }
    violations
}

fn scan_rust_attributes(
    relative: &str,
    text: &str,
    product: bool,
    tests_allowed: bool,
    clippy_allow: &regex::Regex,
    violations: &mut Vec<String>,
) {
    for (index, line) in text.lines().enumerate() {
        if !tests_allowed && (line.contains("#[cfg(test)]") || line.contains("#[test]")) {
            violations.push(format!(
                "{relative}:{}: unit test forbidden outside e2e/tests",
                index + 1
            ));
        }
        if product && line.contains("include!(") {
            violations.push(format!(
                "{relative}:{}: use semantic submodules instead of include!",
                index + 1
            ));
        }
        if product && clippy_allow.is_match(line) {
            violations.push(format!(
                "{relative}:{}: use a documented expect instead of a broad clippy allow",
                index + 1
            ));
        }
    }
    if product {
        for line in in_body_cfg_lines(text) {
            violations.push(format!(
                "{relative}:{line}: in-body cfg attributes are forbidden"
            ));
        }
    }
}

fn generic_bucket_path(path: &Path) -> bool {
    let file_matches = path
        .file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| GENERIC_MODULE_NAMES.contains(&name));
    let directory_matches = path.parent().is_some_and(|parent| {
        parent.components().any(|component| {
            component
                .as_os_str()
                .to_str()
                .is_some_and(|name| GENERIC_MODULE_NAMES.contains(&name))
        })
    });
    file_matches || directory_matches
}

fn frontend_file_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for folder in [root.join("web").join("src"), root.join("desktop")] {
        if !folder.exists() {
            continue;
        }
        for entry in walk_files(&folder) {
            if has_component(&entry, "checks") {
                continue;
            }
            let suffix = entry
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if !FRONTEND_SUFFIXES.contains(&suffix) {
                continue;
            }
            let line_count = read_text(&entry).lines().count();
            if line_count > MAX_FRONTEND_SOURCE_LINES {
                violations.push(format!(
                    "{}: {line_count} lines exceeds {MAX_FRONTEND_SOURCE_LINES}",
                    relative_slash(root, &entry)
                ));
            }
        }
    }
    violations
}

fn directory_file_count_violations(root: &Path) -> Vec<String> {
    let mut roots = PRODUCT_CRATES
        .iter()
        .map(|crate_name| root.join(crate_name).join("src"))
        .collect::<Vec<_>>();
    roots.push(join_relative(root, "e2e/src"));
    roots.push(join_relative(root, "e2e/tests"));
    roots.push(join_relative(root, "web/src"));
    roots.push(join_relative(root, "desktop/src"));
    let mut counts = BTreeMap::<PathBuf, usize>::new();
    for source_root in roots.iter().filter(|path| path.exists()) {
        for entry in walk_files(source_root) {
            let suffix = entry
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if !SOURCE_SUFFIXES.contains(&suffix) {
                continue;
            }
            if let Some(parent) = entry.parent() {
                *counts.entry(parent.to_path_buf()).or_default() += 1;
            }
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > MAX_DIRECTORY_SOURCE_FILES)
        .map(|(directory, count)| {
            format!(
                "{}: {count} source files exceeds {MAX_DIRECTORY_SOURCE_FILES}",
                relative_slash(root, &directory)
            )
        })
        .collect()
}

fn python_and_checks_violations(root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    if root.join("checks").exists() {
        violations.push("checks/: root checks directory is forbidden".to_owned());
    }
    for entry in walk_files(root) {
        if entry.extension().and_then(|value| value.to_str()) == Some("py") {
            violations.push(format!(
                "{}: Python files are forbidden",
                relative_slash(root, &entry)
            ));
        }
    }
    violations
}

struct MaskedRust {
    text: String,
    comments: Vec<(usize, usize)>,
}

fn mask_rust(text: &str) -> MaskedRust {
    let bytes = text.as_bytes();
    let mut masked = bytes.to_vec();
    let mut comments = Vec::new();
    let mut index = 0;
    let mut line = 1;
    let mut column = 1;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            line += 1;
            column = 1;
            index += 1;
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            let end = bytes[index..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |offset| index + offset);
            comments.push((line, column));
            mask_range(&mut masked, index, end);
            advance_position(bytes, index, end, &mut line, &mut column);
            index = end;
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let end = block_comment_end(bytes, index);
            comments.push((line, column));
            mask_range(&mut masked, index, end);
            advance_position(bytes, index, end, &mut line, &mut column);
            index = end;
            continue;
        }
        let string_end = raw_string_end(bytes, index)
            .or_else(|| quoted_string_end(bytes, index))
            .or_else(|| char_literal_end(bytes, index));
        if let Some(end) = string_end {
            mask_range(&mut masked, index, end);
            advance_position(bytes, index, end, &mut line, &mut column);
            index = end;
            continue;
        }
        column += 1;
        index += 1;
    }
    MaskedRust {
        text: String::from_utf8_lossy(&masked).into_owned(),
        comments,
    }
}

fn mask_range(masked: &mut [u8], start: usize, end: usize) {
    for byte in &mut masked[start..end] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn advance_position(bytes: &[u8], start: usize, end: usize, line: &mut usize, column: &mut usize) {
    for byte in &bytes[start..end] {
        if *byte == b'\n' {
            *line += 1;
            *column = 1;
        } else {
            *column += 1;
        }
    }
}

fn block_comment_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 1usize;
    let mut index = start + 2;
    while index + 1 < bytes.len() {
        if bytes[index] == b'/' && bytes[index + 1] == b'*' {
            depth += 1;
            index += 2;
        } else if bytes[index] == b'*' && bytes[index + 1] == b'/' {
            depth -= 1;
            index += 2;
            if depth == 0 {
                return index;
            }
        } else {
            index += 1;
        }
    }
    bytes.len()
}

fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start;
    if bytes.get(index) == Some(&b'b') && bytes.get(index + 1) == Some(&b'r') {
        index += 2;
    } else if bytes.get(index) == Some(&b'r') {
        index += 1;
    } else {
        return None;
    }
    let mut hashes = 0usize;
    while bytes.get(index) == Some(&b'#') {
        hashes += 1;
        index += 1;
    }
    if bytes.get(index) != Some(&b'"') {
        return None;
    }
    index += 1;
    let mut position = index;
    while position < bytes.len() {
        if bytes[position] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && bytes.get(position + matched + 1) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return Some(position + hashes + 1);
            }
        }
        position += 1;
    }
    Some(bytes.len())
}

fn quoted_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = if bytes.get(start) == Some(&b'"') {
        start
    } else if bytes.get(start) == Some(&b'b') && bytes.get(start + 1) == Some(&b'"') {
        start + 1
    } else {
        return None;
    };
    let mut index = quote + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
        } else if bytes[index] == b'"' {
            return Some(index + 1);
        } else {
            index += 1;
        }
    }
    Some(bytes.len())
}

fn char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'\'') {
        return None;
    }
    let mut index = start + 1;
    let mut escaped = false;
    for _ in 0..24 {
        let byte = *bytes.get(index)?;
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'\'' {
            return Some(index + 1);
        } else if byte.is_ascii_whitespace()
            || matches!(
                byte,
                b',' | b';'
                    | b'('
                    | b')'
                    | b'['
                    | b']'
                    | b'{'
                    | b'}'
                    | b'='
                    | b'<'
                    | b'>'
                    | b'+'
                    | b'-'
                    | b'*'
                    | b'/'
            )
        {
            return None;
        }
        index += 1;
    }
    None
}

fn in_body_cfg_lines(text: &str) -> Vec<usize> {
    let mut violations = Vec::new();
    let mut contexts = Vec::<bool>::new();
    let mut pending_function = false;
    for (line_index, line) in text.lines().enumerate() {
        let bytes = line.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index..].starts_with(b"#[cfg(") {
                if contexts.iter().any(|function| *function) {
                    violations.push(line_index + 1);
                }
                index += 5;
            } else if starts_function_keyword(bytes, index) {
                pending_function = true;
                index += 2;
            } else if bytes[index] == b'{' {
                contexts.push(pending_function);
                pending_function = false;
                index += 1;
            } else if bytes[index] == b'}' {
                contexts.pop();
                index += 1;
            } else if bytes[index] == b';' {
                pending_function = false;
                index += 1;
            } else {
                index += 1;
            }
        }
    }
    violations
}

fn starts_function_keyword(bytes: &[u8], index: usize) -> bool {
    if !bytes[index..].starts_with(b"fn") {
        return false;
    }
    let before = index == 0 || !is_identifier_byte(bytes[index - 1]);
    let after_index = index + 2;
    let after = after_index >= bytes.len() || !is_identifier_byte(bytes[after_index]);
    before && after
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
