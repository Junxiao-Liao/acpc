use std::collections::BTreeMap;

pub(crate) fn split_tokens(input: &str) -> Vec<String> {
    split_outside_quotes(input, char::is_whitespace)
}

fn split_outside_quotes(input: &str, separates: impl Fn(char) -> bool) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current: Option<String> = None;
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => current.get_or_insert_default().push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                current.get_or_insert_default();
            }
            None if separates(ch) => parts.extend(current.take()),
            None => current.get_or_insert_default().push(ch),
        }
    }
    parts.extend(current);
    parts
}

pub(crate) fn format_cmd_line(command: &str, args: &[String]) -> String {
    if command.is_empty() {
        return String::new();
    }
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(|token| {
            quote_when(
                token,
                token.is_empty() || token.contains(char::is_whitespace),
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_when(text: &str, needs_quotes: bool) -> String {
    match (text.contains('"'), text.contains('\'')) {
        (false, false) if !needs_quotes => text.to_owned(),
        (false, _) => format!("\"{text}\""),
        (true, false) => format!("'{text}'"),
        (true, true) => text
            .split('"')
            .map(|part| format!("\"{part}\""))
            .collect::<Vec<_>>()
            .join("'\"'"),
    }
}

pub(crate) fn format_env(env: &BTreeMap<String, String>) -> String {
    env.iter()
        .map(|(name, value)| {
            let value = quote_when(value, value.contains([',', ';']));
            format!("{name}={value}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn split_env(text: &str) -> Result<Vec<(String, String)>, String> {
    split_outside_quotes(text, |ch| matches!(ch, ',' | ';'))
        .into_iter()
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| match entry.split_once('=') {
            Some((name, value)) => Ok((name.trim().to_owned(), value.trim().to_owned())),
            None => Err(entry.trim().to_owned()),
        })
        .collect()
}

pub(crate) fn derive_id_from_command(cmd_line: &str) -> String {
    let tokens = split_tokens(cmd_line);
    let Some(first) = tokens.first() else {
        return String::new();
    };
    let basename = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let stripped = basename
        .strip_suffix(".exe")
        .or_else(|| basename.strip_suffix(".cmd"))
        .unwrap_or(basename);
    let cleaned: String = stripped
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .collect();
    if cleaned.eq_ignore_ascii_case("npx") || cleaned.eq_ignore_ascii_case("uvx") {
        for tok in tokens.iter().skip(1) {
            if !tok.starts_with('-') {
                let pkg = tok
                    .rsplit('/')
                    .next()
                    .unwrap_or(tok)
                    .split('@')
                    .next()
                    .unwrap_or(tok);
                let derived: String = pkg
                    .chars()
                    .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
                    .collect();
                if !derived.is_empty() {
                    return derived;
                }
            }
        }
    }
    cleaned
}

pub(crate) fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
