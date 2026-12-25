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

struct ShellCharacter {
    ch: char,
    next: Option<char>,
    escaped: bool,
    double_quoted: bool,
}

pub(crate) fn shell_has_operators(input: &str) -> bool {
    any_outside_single_quotes(input, |character| {
        let ch = character.ch;
        let substitutes = ch == '`' || (ch == '$' && character.next == Some('('));
        let joins = matches!(ch, ';' | '|' | '&' | '<' | '>' | '\n' | '\r');
        !character.escaped && (substitutes || (joins && !character.double_quoted))
    })
}

pub(crate) fn could_run_several_commands(input: &str) -> bool {
    let special = |ch: char| matches!(ch, ';' | '&' | '|' | '`' | '$' | '<' | '>' | '\n' | '\r');
    if cfg!(windows) {
        input.contains(special)
    } else {
        any_outside_single_quotes(input, |character| special(character.ch))
    }
}

fn any_outside_single_quotes(input: &str, wanted: impl Fn(&ShellCharacter) -> bool) -> bool {
    let has_several_lines = input.contains(['\n', '\r']);
    let mut in_single = false;
    let mut double_quoted = false;
    let mut escaped = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        let next = chars.peek().copied();
        if in_single {
            let end_depends_on_the_shell = ch == '\\' && next == Some('\'');
            if end_depends_on_the_shell {
                return true;
            }
            in_single = ch != '\'';
            continue;
        }
        let could_start_a_comment = ch == '#' && has_several_lines && !escaped && !double_quoted;
        let character = ShellCharacter {
            ch,
            next,
            escaped,
            double_quoted,
        };
        if could_start_a_comment || wanted(&character) {
            return true;
        }
        match ch {
            '"' if !escaped => double_quoted = !double_quoted,
            '\'' if !escaped && !double_quoted => in_single = true,
            _ => {}
        }
        escaped = ch == '\\' && !escaped;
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
