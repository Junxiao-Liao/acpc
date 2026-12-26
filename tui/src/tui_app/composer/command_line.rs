use std::collections::BTreeMap;
use std::iter::Peekable;
use std::str::Chars;

pub(crate) fn split_tokens(input: &str) -> Vec<String> {
    let mut chars = input.chars().peekable();
    std::iter::from_fn(|| next_token(&mut chars)).collect()
}

fn next_token(chars: &mut Peekable<Chars<'_>>) -> Option<String> {
    while chars.next_if(|ch| ch.is_whitespace()).is_some() {}
    chars.peek()?;
    let mut token = String::new();
    while let Some(ch) = chars.next_if(|ch| !ch.is_whitespace()) {
        match ch {
            '"' => token.push_str(&rest_of_double_quoted(chars)),
            '\'' => token.extend(chars.by_ref().take_while(|ch| *ch != '\'')),
            '\\' => token.push(
                chars
                    .next_if(|next| matches!(next, ' ' | '\t' | '"' | '\''))
                    .unwrap_or('\\'),
            ),
            _ => token.push(ch),
        }
    }
    Some(token)
}

fn rest_of_double_quoted(chars: &mut Peekable<Chars<'_>>) -> String {
    let mut text = String::new();
    while let Some(ch) = chars.next_if(|ch| *ch != '"') {
        text.push(match ch {
            '\\' => chars
                .next_if(|next| matches!(next, '\\' | '"'))
                .unwrap_or('\\'),
            _ => ch,
        });
    }
    chars.next();
    text
}

pub(crate) fn format_cmd_line(command: &str, args: &[String]) -> String {
    if command.is_empty() {
        return String::new();
    }
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(quote_if_needed)
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_if_needed(token: &str) -> String {
    let needed = token.is_empty()
        || token.ends_with('\\')
        || token.contains(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\''));
    if needed {
        double_quoted(token)
    } else {
        token.to_owned()
    }
}

fn double_quoted(text: &str) -> String {
    let mut quoted = String::from('"');
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let read_as_escape = chars.peek().is_none_or(|next| matches!(next, '\\' | '"'));
        if ch == '"' || (ch == '\\' && read_as_escape) {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

pub(crate) fn split_environment(input: &str) -> Vec<String> {
    let mut chars = input.chars().peekable();
    let mut entries: Vec<String> = Vec::new();
    while chars.peek().is_some() {
        let mut between = String::new();
        while let Some(ch) = chars.next_if(|ch| ch.is_whitespace() || separates_variables(*ch)) {
            between.push(ch);
        }
        if chars.next_if_eq(&'"').is_some() {
            entries.push(rest_of_double_quoted(&mut chars));
            continue;
        }
        let mut entry = String::new();
        while let Some(ch) = chars.next_if(|ch| !separates_variables(*ch)) {
            entry.push(ch);
        }
        let entry = entry.trim_end();
        match entries.last_mut() {
            _ if entry.is_empty() => {}
            Some(earlier) if !entry.contains('=') => {
                earlier.push_str(&between);
                earlier.push_str(entry);
            }
            _ => entries.push(entry.to_owned()),
        }
    }
    entries
}

pub(crate) fn format_environment(variables: &BTreeMap<String, String>) -> String {
    variables
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .map(|entry| {
            if entry.contains(separates_variables) || entry.trim() != entry {
                double_quoted(&entry)
            } else {
                entry
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn separates_variables(ch: char) -> bool {
    matches!(ch, ',' | ';')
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
