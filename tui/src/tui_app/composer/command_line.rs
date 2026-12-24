pub(crate) fn split_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

pub(crate) fn format_cmd_line(command: &str, args: &[String]) -> String {
    if command.is_empty() {
        return String::new();
    }
    if args.is_empty() {
        return command.to_owned();
    }
    let mut parts = vec![quote_if_needed(command)];
    for arg in args {
        parts.push(quote_if_needed(arg));
    }
    parts.join(" ")
}

fn quote_if_needed(token: &str) -> String {
    if token.chars().any(char::is_whitespace) {
        format!("\"{token}\"")
    } else {
        token.to_owned()
    }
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
