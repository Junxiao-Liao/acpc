use acpc_core::approvals::FormView;
use rust_i18n::t;
use serde_json::{Map, Value};

use crate::cli::terminal_output::write_stderr_line;
use crate::strings::cli;

pub(crate) fn render_form(view: &FormView) {
    write_stderr_line(t!(
        cli::PLAIN_FORM_INPUT_REQUESTED,
        message = view.card.message
    ));
    write_stderr_line(t!(cli::PLAIN_FORM_CREDENTIAL_WARNING));
    for field in &view.fields {
        let mut details = vec![field.kind.to_owned()];
        if field.required {
            details.push(t!(cli::PLAIN_FORM_REQUIRED).into_owned());
        } else {
            details.push(t!(cli::PLAIN_FORM_OPTIONAL).into_owned());
        }
        if let Some(title) = &field.title {
            details.push(title.clone());
        }
        if !field.options.is_empty() {
            details.push(
                t!(cli::PLAIN_FORM_OPTIONS, options = field.options.join(" | ")).into_owned(),
            );
        }
        write_stderr_line(format_args!("- {} ({})", field.name, details.join(", ")));
    }
    write_stderr_line(t!(cli::PLAIN_FORM_ACTIONS_LINE));
}

pub(crate) fn parse_answer(line: &str) -> Result<Map<String, Value>, ()> {
    let Some(encoded) = line.strip_prefix("/answer ") else {
        return Err(());
    };
    if encoded.len() > 16 * 1024 {
        return Err(());
    }
    serde_json::from_str::<Map<String, Value>>(encoded).map_err(|_| ())
}
