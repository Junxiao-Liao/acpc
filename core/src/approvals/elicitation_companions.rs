use serde_json::{Map, Value};

use crate::approvals::elicitation_form::{FieldKind, FormField};

fn companion_names(base: &str) -> (Vec<String>, Vec<String>) {
    if base == "answer" {
        (
            vec!["other".to_owned(), "custom".to_owned()],
            vec!["note".to_owned()],
        )
    } else {
        (
            vec![format!("{base}_other"), format!("{base}_custom")],
            vec![format!("{base}_note")],
        )
    }
}

pub(super) fn matching_companion<'a>(
    fields: &'a [FormField],
    base: &str,
    other: bool,
) -> Option<&'a FormField> {
    let (other_names, note_names) = companion_names(base);
    let candidates = if other { other_names } else { note_names };
    fields.iter().find(|field| {
        field.name != base
            && candidates.iter().any(|candidate| candidate == &field.name)
            && matches!(field.kind, FieldKind::String)
            && field.choices.is_empty()
    })
}

pub(super) fn is_companion_field(fields: &[FormField], name: &str) -> bool {
    fields.iter().any(|field| {
        field.name != name && {
            let (other_names, note_names) = companion_names(&field.name);
            other_names
                .iter()
                .chain(note_names.iter())
                .any(|candidate| candidate == name)
        }
    })
}

pub(super) fn non_empty_string(content: &Map<String, Value>, key: &str) -> Option<String> {
    content
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
