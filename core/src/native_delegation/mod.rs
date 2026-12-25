use std::collections::BTreeMap;

use acpc_protocol::negotiation::Capabilities;
use rust_i18n::t;
use serde_json::{Map, Value, json};

use crate::diagnostics::{LogFields, log_error};
use crate::prompts::NO_NATIVE_DELEGATION;
use crate::strings::native_delegation::SWITCH_NOT_APPLIED;
use private_files::{PrivateDirectory, WrittenFile, write_file};
use switches::{Switch, flag_value, switch_for};

mod launch;
mod private_files;
mod switches;

pub(crate) use launch::{initialize, start_harness};

const NEGOTIATED_SWITCH: &str = "acpc/nativeDelegation";
const FILE_PLACEHOLDER: &str = "{file}";

pub struct NativeDelegation {
    session_meta: Map<String, Value>,
    needs_instruction: bool,
}

impl Default for NativeDelegation {
    fn default() -> Self {
        Self {
            session_meta: Map::new(),
            needs_instruction: true,
        }
    }
}

impl NativeDelegation {
    pub(crate) fn session_meta(&self, capabilities: Capabilities) -> Option<Value> {
        let mut meta = self.session_meta.clone();
        if capabilities.native_delegation_switch {
            meta.insert(NEGOTIATED_SWITCH.to_owned(), json!(false));
        }
        (!meta.is_empty()).then_some(Value::Object(meta))
    }

    pub(crate) fn instruction(&self, capabilities: Capabilities) -> Option<&'static str> {
        (self.needs_instruction && !capabilities.native_delegation_switch)
            .then_some(NO_NATIVE_DELEGATION)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchPlace {
    ThisMachine,
    Container,
}

pub struct PreparedLaunch {
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub native_delegation: NativeDelegation,
    pub(crate) changed_arguments: bool,
    pub(crate) private_files: Option<PrivateDirectory>,
}

impl PreparedLaunch {
    fn as_configured(args: &[String], env: &BTreeMap<String, String>) -> Self {
        Self {
            args: args.to_vec(),
            env: env.clone(),
            native_delegation: NativeDelegation::default(),
            changed_arguments: false,
            private_files: None,
        }
    }
}

pub fn prepare_launch(
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    place: LaunchPlace,
) -> PreparedLaunch {
    let Some(switch) = switch_for(command, args) else {
        return PreparedLaunch::as_configured(args, env);
    };
    let file = match (&switch.file, place) {
        (None, _) => None,
        (Some(_), LaunchPlace::Container) => return PreparedLaunch::as_configured(args, env),
        (Some(file), LaunchPlace::ThisMachine) => match write_file(file, env) {
            Ok(written) => Some(written),
            Err(error) => {
                report_unapplied(command, &error);
                return PreparedLaunch::as_configured(args, env);
            }
        },
    };
    let changed = switched_arguments(switch, args, file.as_ref());
    let (env, environment_applied) = switched_environment(switch, env, place);
    PreparedLaunch {
        changed_arguments: changed != args,
        args: changed,
        env,
        native_delegation: NativeDelegation {
            session_meta: switch.session_meta.clone(),
            needs_instruction: switch.also_instruct || !environment_applied,
        },
        private_files: file.map(|file| file.directory),
    }
}

fn report_unapplied(command: &str, error: &anyhow::Error) {
    log_error(
        "native_delegation",
        "switch_not_applied",
        t!(
            SWITCH_NOT_APPLIED,
            command = command,
            error = format!("{error:#}")
        ),
        &LogFields::new(),
    );
}

fn switched_arguments(switch: &Switch, args: &[String], file: Option<&WrittenFile>) -> Vec<String> {
    let path = file.map_or("", |file| file.path.as_str());
    let filled = |argument: &String| argument.replace(FILE_PLACEHOLDER, path);
    let direct = switch
        .leading_arguments
        .iter()
        .map(filled)
        .chain(args.iter().cloned())
        .chain(switch.arguments.iter().map(filled))
        .collect();
    switch
        .argument_lists
        .iter()
        .fold(direct, |args, (flag, values)| {
            with_argument_list(args, flag, values)
        })
}

fn with_argument_list(args: Vec<String>, flag: &str, values: &[String]) -> Vec<String> {
    let attached = args
        .iter()
        .any(|argument| flag_value(argument, flag).is_some());
    let detached = !attached
        && args
            .iter()
            .zip(args.iter().skip(1))
            .any(|(argument, value)| argument == flag && !value.starts_with('-'));
    let mut result = Vec::with_capacity(args.len() + 1);
    let mut value_follows = false;
    for argument in args {
        result.push(match flag_value(&argument, flag) {
            Some(list) => format!("{flag}={}", with_values(list, values)),
            None if value_follows => with_values(&argument, values),
            None => argument.clone(),
        });
        value_follows = detached && argument == flag;
    }
    if !attached && !detached {
        result.push(format!("{flag}={}", with_values("", values)));
    }
    result
}

fn with_values(list: &str, values: &[String]) -> String {
    let existing: Vec<&str> = list
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    let missing = values
        .iter()
        .map(String::as_str)
        .filter(|value| !existing.contains(value));
    existing
        .iter()
        .copied()
        .chain(missing)
        .collect::<Vec<_>>()
        .join(",")
}

fn switched_environment(
    switch: &Switch,
    configured: &BTreeMap<String, String>,
    place: LaunchPlace,
) -> (BTreeMap<String, String>, bool) {
    let current = |name: &String| {
        configured.get(name).cloned().or_else(|| {
            (place == LaunchPlace::ThisMachine)
                .then(|| std::env::var(name).ok())
                .flatten()
        })
    };
    let lists = switch.env_lists.iter().map(|(name, values)| {
        let list = current(name).unwrap_or_default();
        (name.clone(), with_values(&list, values))
    });
    let documents: Vec<_> = switch
        .env_json
        .iter()
        .map(|(name, patch)| (name, patched_document(current(name).as_deref(), patch)))
        .collect();
    let applied = documents.iter().all(|(_, document)| document.is_some());
    let mut env = configured.clone();
    env.extend(switch.env.clone());
    env.extend(lists);
    env.extend(
        documents
            .into_iter()
            .filter_map(|(name, document)| Some((name.clone(), document?))),
    );
    (env, applied)
}

fn patched_document(current: Option<&str>, patch: &Value) -> Option<String> {
    let base = match current.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => serde_json::from_str(text).ok()?,
        None => Value::Object(Map::new()),
    };
    merged(base, patch).map(|document| document.to_string())
}

fn merged(base: Value, patch: &Value) -> Option<Value> {
    match (base, patch) {
        (Value::Null, patch) => Some(patch.clone()),
        (Value::Object(mut base), Value::Object(patch)) => {
            for (key, value) in patch {
                let current = base.remove(key).unwrap_or(Value::Null);
                base.insert(key.clone(), merged(current, value)?);
            }
            Some(Value::Object(base))
        }
        (_, Value::Object(_)) => None,
        (_, patch) => Some(patch.clone()),
    }
}
