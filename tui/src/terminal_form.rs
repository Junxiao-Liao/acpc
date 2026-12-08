use acpc_core::approvals::FormView;
use serde_json::{Map, Value};

pub fn render_form(view: &FormView) {
    eprintln!("Input requested: {}", view.card.message);
    eprintln!("Do not enter credentials, tokens, passwords, keys, or recovery codes.");
    for field in &view.fields {
        let mut details = vec![field.kind.to_owned()];
        if field.required {
            details.push("required".to_owned());
        } else {
            details.push("optional".to_owned());
        }
        if let Some(title) = &field.title {
            details.push(title.clone());
        }
        if !field.options.is_empty() {
            details.push(format!("options: {}", field.options.join(" | ")));
        }
        eprintln!("- {} ({})", field.name, details.join(", "));
    }
    eprintln!("Use /answer <JSON object>, /decline, or /cancel.");
}

pub fn parse_answer(line: &str) -> Result<Map<String, Value>, ()> {
    let Some(encoded) = line.strip_prefix("/answer ") else {
        return Err(());
    };
    if encoded.len() > 16 * 1024 {
        return Err(());
    }
    serde_json::from_str::<Map<String, Value>>(encoded).map_err(|_| ())
}
