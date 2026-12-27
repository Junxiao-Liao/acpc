use std::io::{BufRead, IsTerminal, Write};

use anyhow::ensure;
use rust_i18n::t;

use super::strings::{ANSWER_MISSING, NO_ANSWER, NOT_UNDERSTOOD};

pub(super) struct Question<'a> {
    pub text: &'a str,
    pub usual: Option<String>,
    pub is_secret: bool,
}

#[expect(clippy::print_stdout, reason = "questions of a command")]
fn show(text: &str) -> anyhow::Result<()> {
    print!("{text} ");
    Ok(std::io::stdout().flush()?)
}

fn read(is_secret: bool) -> anyhow::Result<String> {
    let input = std::io::stdin();
    if is_secret && input.is_terminal() {
        return Ok(rpassword::read_password()?.trim().to_owned());
    }
    let mut line = String::new();
    let length = input.lock().read_line(&mut line)?;
    ensure!(length > 0, t!(NO_ANSWER).into_owned());
    Ok(line.trim().to_owned())
}

impl Question<'_> {
    pub(super) fn ask<T>(&self, understand: impl Fn(&str) -> Option<T>) -> anyhow::Result<T> {
        loop {
            match &self.usual {
                Some(usual) if self.is_secret && !usual.is_empty() => {
                    show(&format!("{} [{}]:", self.text, "*".repeat(8)))?;
                }
                Some(usual) if !usual.is_empty() => show(&format!("{} [{usual}]:", self.text))?,
                _ => show(&format!("{}:", self.text))?,
            }
            let mut answer = read(self.is_secret)?;
            if answer.is_empty() {
                match &self.usual {
                    Some(usual) => answer.clone_from(usual),
                    None => {
                        super::say(&t!(ANSWER_MISSING));
                        continue;
                    }
                }
            }
            match understand(&answer) {
                Some(understood) => return Ok(understood),
                None => super::say(&t!(NOT_UNDERSTOOD)),
            }
        }
    }
}
