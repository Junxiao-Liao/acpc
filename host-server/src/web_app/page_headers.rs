use anyhow::Context;
use axum::http::{HeaderMap, HeaderName, HeaderValue};

pub(super) struct PageHeaders(Vec<Rule>);

struct Rule {
    pages: String,
    name: HeaderName,
    value: HeaderValue,
}

impl PageHeaders {
    pub(super) fn parse(text: &str) -> anyhow::Result<Self> {
        let mut pages = None;
        let mut rules = Vec::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            if line.starts_with(char::is_whitespace) {
                let pages: &String = pages.as_ref().with_context(|| line.to_owned())?;
                rules.push(Rule::parse(pages, line).with_context(|| line.to_owned())?);
            } else {
                pages = Some(line.trim().to_owned());
            }
        }
        Ok(Self(rules))
    }

    pub(super) fn add_to(&self, path: &str, headers: &mut HeaderMap) {
        for rule in self.0.iter().filter(|rule| rule.covers(path)) {
            headers.insert(rule.name.clone(), rule.value.clone());
        }
    }
}

impl Rule {
    fn parse(pages: &str, line: &str) -> Option<Self> {
        let (name, value) = line.split_once(':')?;
        Some(Self {
            pages: pages.to_owned(),
            name: name.trim().parse().ok()?,
            value: value.trim().parse().ok()?,
        })
    }

    fn covers(&self, path: &str) -> bool {
        self.pages
            .strip_suffix('*')
            .map_or(self.pages == path, |start| path.starts_with(start))
    }
}
