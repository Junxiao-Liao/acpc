use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::diagnostics::{LogFields, log_error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchFile {
    switch: Vec<Switch>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Switch {
    packages: Vec<String>,
    executables: Vec<String>,
    conflicting_arguments: Vec<String>,
    pub also_instruct: bool,
    pub leading_arguments: Vec<String>,
    pub arguments: Vec<String>,
    pub argument_lists: BTreeMap<String, Vec<String>>,
    pub env: BTreeMap<String, String>,
    pub env_lists: BTreeMap<String, Vec<String>>,
    pub env_json: BTreeMap<String, Value>,
    pub session_meta: Map<String, Value>,
    pub file: Option<PrivateFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PrivateFile {
    pub name: String,
    #[serde(default)]
    pub content: String,
    pub copy_of: Option<UserConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UserConfig {
    pub path: String,
    pub set: Map<String, Value>,
}

static SWITCHES: LazyLock<Vec<Switch>> =
    LazyLock::new(
        || match toml::from_str::<SwitchFile>(include_str!("switches.toml")) {
            Ok(file) => file.switch,
            Err(error) => {
                log_error(
                    "native_delegation",
                    "switches_unreadable",
                    format!("{error:#}"),
                    &LogFields::new(),
                );
                Vec::new()
            }
        },
    );

pub(super) fn switch_for(command: &str, args: &[String]) -> Option<&'static Switch> {
    let words = || std::iter::once(command).chain(args.iter().map(String::as_str));
    let executable = executable_name(command);
    SWITCHES
        .iter()
        .find(|switch| {
            switch
                .packages
                .iter()
                .any(|package| words().any(|word| names_package(word, package)))
        })
        .or_else(|| {
            SWITCHES.iter().find(|switch| {
                switch
                    .executables
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&executable))
            })
        })
        .filter(|switch| {
            !args.iter().any(|argument| {
                switch
                    .conflicting_arguments
                    .iter()
                    .any(|flag| flag_value(argument, flag).is_some() || argument == flag)
            })
        })
}

pub(super) fn flag_value<'a>(argument: &'a str, flag: &str) -> Option<&'a str> {
    argument.strip_prefix(flag)?.strip_prefix('=')
}

fn names_package(word: &str, package: &str) -> bool {
    let word = flag_value(word, "--package").unwrap_or(word);
    let exact_or_versioned = word
        .strip_prefix(package)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('@'));
    exact_or_versioned
        || word
            .replace('\\', "/")
            .contains(&format!("node_modules/{package}/"))
}

pub(super) fn executable_name(command: &str) -> String {
    let file = command.rsplit(['/', '\\']).next().unwrap_or(command);
    [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .find_map(|extension| {
            let split = file.len().checked_sub(extension.len())?;
            let (stem, end) = file.split_at_checked(split)?;
            end.eq_ignore_ascii_case(extension).then_some(stem)
        })
        .unwrap_or(file)
        .to_owned()
}
