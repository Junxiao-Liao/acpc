use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{read_text, walk_files};

fn is_strings_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "strings.rs" || name.ends_with("_strings.rs"))
        || path.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new("strings"))
}

pub(super) fn locale_rule_violations(root: &Path) -> Vec<String> {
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
            let text = read_text(&path);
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
            let text = read_text(&path);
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
