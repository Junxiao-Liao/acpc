use std::borrow::Cow;

use serde_json::Value;

const PLACES_OF_ARGUMENTS: [&str; 4] = [
    "/params/update/rawInput",
    "/params/toolCall/rawInput",
    "/params/subject/toolCall/rawInput",
    "/params/subject/rawInput",
];

pub fn with_readable_arguments(mut message: Value) -> Value {
    for place in PLACES_OF_ARGUMENTS {
        if let Some(input) = message.pointer_mut(place)
            && let Some(arguments) = arguments_written_as_text(input)
        {
            *input = arguments;
        }
    }
    message
}

pub fn readable_arguments(input: &Value) -> Cow<'_, Value> {
    arguments_written_as_text(input).map_or(Cow::Borrowed(input), Cow::Owned)
}

fn arguments_written_as_text(input: &Value) -> Option<Value> {
    let fields = input.as_object().filter(|fields| fields.len() == 1)?;
    let text = fields.get("operation").and_then(Value::as_str)?;
    serde_json::from_str(text).ok().filter(Value::is_object)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileChange<'a> {
    pub paths: Vec<&'a str>,
    pub old_text: &'a str,
    pub new_text: &'a str,
    pub patch: &'a str,
}

pub fn file_changes(value: &Value) -> Vec<FileChange<'_>> {
    let mut changes = Vec::new();
    collect_file_changes(value, &mut changes);
    changes
}

fn collect_file_changes<'a>(value: &'a Value, changes: &mut Vec<FileChange<'a>>) {
    if let Some(items) = value.as_array() {
        for item in items {
            collect_file_changes(item, changes);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    let text = |keys: [&str; 2]| {
        keys.iter()
            .find_map(|key| object.get(*key))
            .and_then(Value::as_str)
    };
    let has_both_sides = object.contains_key("path")
        && (object.contains_key("oldText") || object.contains_key("newText"));
    let is_diff = object
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("diff"));
    let change = if has_both_sides {
        Some(FileChange {
            paths: text(["path", "path"]).into_iter().collect(),
            old_text: text(["oldText", "old_text"]).unwrap_or_default(),
            new_text: text(["newText", "new_text"]).unwrap_or_default(),
            patch: "",
        })
    } else if is_diff {
        Some(patched_files(value))
    } else {
        None
    };
    changes.extend(
        change.filter(|change| {
            has_both_sides || !change.patch.is_empty() || !change.paths.is_empty()
        }),
    );
    for nested in object.values() {
        collect_file_changes(nested, changes);
    }
}

fn patched_files(diff: &Value) -> FileChange<'_> {
    let mut paths = Vec::new();
    if let Some(changes) = diff.get("changes") {
        collect_paths(changes, &mut paths);
    }
    add_path(diff, &mut paths);
    FileChange {
        paths,
        patch: diff.get("patch").and_then(patch_text).unwrap_or_default(),
        ..FileChange::default()
    }
}

fn patch_text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("text").and_then(Value::as_str))
}

fn collect_paths<'a>(value: &'a Value, paths: &mut Vec<&'a str>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_paths(item, paths);
            }
        }
        Value::Object(object) => {
            add_path(value, paths);
            for nested in object.values() {
                collect_paths(nested, paths);
            }
        }
        _ => {}
    }
}

fn add_path<'a>(value: &'a Value, paths: &mut Vec<&'a str>) {
    if let Some(path) = value.get("path").and_then(Value::as_str)
        && !paths.contains(&path)
    {
        paths.push(path);
    }
}

pub fn locations(value: &Value) -> Vec<String> {
    match value {
        Value::String(path) => vec![path.clone()],
        Value::Array(items) => items.iter().flat_map(locations).collect(),
        Value::Object(_) => location(value).into_iter().collect(),
        _ => Vec::new(),
    }
}

fn location(value: &Value) -> Option<String> {
    let path = ["path", "file", "uri"]
        .iter()
        .find_map(|key| value.get(*key))
        .and_then(Value::as_str)?;
    let number = |keys: [&str; 2]| {
        keys.iter()
            .find_map(|key| value.get(*key))
            .and_then(Value::as_u64)
    };
    let Some(line) = number(["line", "lineNumber"]) else {
        return Some(path.to_owned());
    };
    Some(match number(["column", "columnNumber"]) {
        Some(column) => format!("{path}:{line}:{column}"),
        None => format!("{path}:{line}"),
    })
}
