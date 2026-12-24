pub(crate) fn shell_words(input: &str) -> Option<Vec<String>> {
    #[derive(PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = Quote::None;
    let mut in_word = false;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Quote::None if ch.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            Quote::None if ch == '\'' => {
                quote = Quote::Single;
                in_word = true;
            }
            Quote::None if ch == '"' => {
                quote = Quote::Double;
                in_word = true;
            }
            Quote::None if ch == '\\' => {
                word.push(chars.next()?);
                in_word = true;
            }
            Quote::Single if ch == '\'' => quote = Quote::None,
            Quote::Double if ch == '"' => quote = Quote::None,
            Quote::Double if ch == '\\' => {
                let escaped = chars.next()?;
                match escaped {
                    '"' | '\\' => word.push(escaped),
                    other => {
                        word.push('\\');
                        word.push(other);
                    }
                }
                in_word = true;
            }
            _ => {
                word.push(ch);
                in_word = true;
            }
        }
    }
    if quote != Quote::None {
        return None;
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

pub(crate) fn shell_has_operators(input: &str) -> bool {
    #[derive(PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut quote = Quote::None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        let single_quoted = quote == Quote::Single;
        match quote {
            Quote::None if ch == '\'' => quote = Quote::Single,
            Quote::None if ch == '"' => quote = Quote::Double,
            Quote::Single if ch == '\'' => quote = Quote::None,
            Quote::Double if ch == '"' => quote = Quote::None,
            Quote::None if ch == '\\' => {
                chars.next();
            }
            Quote::Double if ch == '\\' => {
                chars.next();
            }
            _ => {
                if ch == '`' && !single_quoted {
                    return true;
                }
                if quote == Quote::None
                    && (matches!(ch, ';' | '|' | '&' | '<' | '>' | '\n' | '\r')
                        || (ch == '$' && chars.peek() == Some(&'(')))
                {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn shell_word_list(input: &str) -> Option<Vec<String>> {
    shell_words(input)
}

pub(crate) fn shell_join(words: &[&str]) -> String {
    words
        .iter()
        .map(|word| shell_quote_word(word))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn shell_quote_word(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':'))
    {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}
