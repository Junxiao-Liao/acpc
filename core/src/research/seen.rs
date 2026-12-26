use std::collections::{HashSet, VecDeque};

use acpc_protocol::orchestration::{PassageOrigin, ResearchActivityKind};
use serde_json::Value;

use crate::approvals::addresses_in;
use crate::orchestration::permission::{is_delegation_mcp_tool_call, tool_command_text};

const TEXT_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const URL_LIMIT: usize = 20_000;
const ACTIVITY_LIMIT: usize = 3000;
const ACTIVITY_TEXT_LIMIT_BYTES: usize = 200;
const SEARCHED_WORDS: [&str; 2] = ["query", "pattern"];
const SAVING_TOOL: &str = "save_passage";

#[derive(Default)]
pub(super) struct SeenByTools {
    own_calls: HashSet<String>,
    calls: VecDeque<SeenCall>,
    urls: VecDeque<String>,
    pub(super) searches: usize,
    pub(super) pages: usize,
}

#[derive(Default)]
struct SeenCall {
    id: String,
    kind: Option<String>,
    request: Option<WebRequest>,
    completed: bool,
    addresses: HashSet<String>,
    content: String,
    raw_output: String,
    chunks: String,
}

impl SeenCall {
    fn shows(&self, text: &str) -> bool {
        self.content.contains(text)
            || self.raw_output.contains(text)
            || comparable(&self.chunks).contains(text)
    }

    fn size(&self) -> usize {
        self.content.len() + self.raw_output.len() + self.chunks.len()
    }

    fn follow(&mut self, update: &Value, status: Option<&str>) {
        if let Some(kind) = update.get("kind").and_then(Value::as_str) {
            self.kind = Some(kind.to_owned());
        }
        let opened = opened_addresses(self.kind.as_deref(), update);
        if self.request.is_none() {
            self.request = web_request(&opened, update);
        }
        self.addresses.extend(opened.into_iter().map(str::to_owned));
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call_content_chunk") {
            for text in update.get("content").map_or_default(text_leaves) {
                self.chunks.push_str(text);
            }
            return;
        }
        if status == Some("pending") {
            return;
        }
        for (part, known) in [
            ("content", &mut self.content),
            ("rawOutput", &mut self.raw_output),
        ] {
            let shown = update.get(part).map_or_default(text_leaves).join("\n");
            if !shown.is_empty() {
                *known = comparable(&shown);
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct WebRequest {
    pub kind: ResearchActivityKind,
    pub text: String,
}

pub(super) struct WebActivity {
    pub id: String,
    pub request: WebRequest,
}

impl SeenByTools {
    pub(super) fn add(&mut self, worker: Option<&str>, update: &Value) -> Option<WebActivity> {
        let id = format!(
            "{}:{}",
            worker.unwrap_or_default(),
            update.get("toolCallId").and_then(Value::as_str)?
        );
        if self.own_calls.contains(&id) {
            return None;
        }
        if is_own_tool(update) {
            self.calls.retain(|call| call.id != id);
            self.own_calls.insert(id);
            return None;
        }
        let known = self.calls.iter().position(|call| call.id == id);
        let mut call = known
            .and_then(|index| self.calls.remove(index))
            .unwrap_or_default();
        call.id = id;
        let activity = self.follow(&mut call, update);
        self.calls.push_back(call);
        self.forget_oldest_output();
        activity
    }

    pub(super) fn origin(&self, url: &str, excerpt: &str) -> PassageOrigin {
        let excerpt = comparable(excerpt);
        let page = page_address(url);
        let opened = self.urls.iter().any(|seen| seen == page);
        let page = comparable(page);
        let shown = self
            .calls
            .iter()
            .any(|call| call.shows(&excerpt) && (opened || call.shows(&page)));
        match (shown, opened) {
            (true, _) => PassageOrigin::ToolOutput,
            (false, true) => PassageOrigin::ToolUrl,
            (false, false) => PassageOrigin::Unseen,
        }
    }

    pub(super) fn web_was_read(&self) -> bool {
        self.searches + self.pages > 0
    }

    fn remember_url(&mut self, url: &str) {
        let page = page_address(url);
        if self.urls.iter().any(|seen| seen == page) {
            return;
        }
        if self.urls.len() == URL_LIMIT {
            self.urls.pop_front();
        }
        self.urls.push_back(page.to_owned());
    }

    fn follow(&mut self, call: &mut SeenCall, update: &Value) -> Option<WebActivity> {
        let status = update.get("status").and_then(Value::as_str);
        call.follow(update, status);
        let just_completed =
            status == Some("completed") && !std::mem::replace(&mut call.completed, true);
        if call.completed {
            for url in call.addresses.drain() {
                self.remember_url(&url);
            }
        }
        let request = call.request.clone().filter(|_| just_completed)?;
        self.count(&call.id, request)
    }

    fn count(&mut self, id: &str, request: WebRequest) -> Option<WebActivity> {
        match request.kind {
            ResearchActivityKind::Search => self.searches += 1,
            ResearchActivityKind::Page => self.pages += 1,
        }
        (self.searches + self.pages <= ACTIVITY_LIMIT).then(|| WebActivity {
            id: id.to_owned(),
            request,
        })
    }

    fn forget_oldest_output(&mut self) {
        let mut size: usize = self.calls.iter().map(SeenCall::size).sum();
        while size > TEXT_LIMIT_BYTES
            && let Some(oldest) = self.calls.pop_front()
        {
            size -= oldest.size();
        }
    }
}

pub(super) fn page_address(url: &str) -> &str {
    url.split('#').next().unwrap_or(url).trim_end_matches('/')
}

fn is_own_tool(update: &Value) -> bool {
    let mut described = ["title", "name", "rawInput"]
        .iter()
        .filter_map(|field| update.get(field))
        .flat_map(text_leaves);
    is_delegation_mcp_tool_call(update, &Value::Null)
        || described.any(|text| text.contains(SAVING_TOOL))
        || tool_command_text(update)
            .is_some_and(|command| command.contains("acpc-worker") || command.contains(" _worker "))
}

fn opened_addresses<'a>(kind: Option<&str>, update: &'a Value) -> Vec<&'a str> {
    if matches!(kind, Some("edit" | "delete" | "move")) {
        return Vec::new();
    }
    let input = update.get("rawInput").unwrap_or(&Value::Null);
    let asked: Vec<&str> = match input {
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, _)| !SEARCHED_WORDS.contains(&name.as_str()))
            .flat_map(|(_, value)| text_leaves(value))
            .collect(),
        Value::Null if kind == Some("fetch") => update.get("title").map_or_default(text_leaves),
        other => text_leaves(other),
    };
    let is_address = |text: &&str| is_web_address(text) && !text.contains(char::is_whitespace);
    let addresses: Vec<&str> = asked.iter().copied().filter(is_address).collect();
    if addresses.is_empty() && matches!(kind, Some("fetch" | "execute")) {
        asked.into_iter().flat_map(web_addresses).collect()
    } else {
        addresses
    }
}

fn web_request(opened: &[&str], update: &Value) -> Option<WebRequest> {
    let request = |kind, text: &str| WebRequest {
        kind,
        text: one_line(text),
    };
    if let Some(url) = opened.first() {
        return Some(request(ResearchActivityKind::Page, url));
    }
    let input = update.get("rawInput")?;
    input
        .get("query")
        .and_then(Value::as_str)
        .filter(|_| input.get("path").is_none() && input.get("pattern").is_none())
        .map(|query| request(ResearchActivityKind::Search, query))
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = line.floor_char_boundary(ACTIVITY_TEXT_LIMIT_BYTES);
    line.get(..end).unwrap_or_default().to_owned()
}

fn text_leaves(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text],
        Value::Array(items) => items.iter().flat_map(text_leaves).collect(),
        Value::Object(map) => {
            let is_picture = map.get("type").and_then(Value::as_str) == Some("image");
            map.iter()
                .filter(|(name, _)| !(is_picture && matches!(name.as_str(), "data" | "source")))
                .flat_map(|(_, value)| text_leaves(value))
                .collect()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

pub(super) fn web_addresses(text: &str) -> impl Iterator<Item = &str> {
    addresses_in(text)
        .filter(|address| is_web_address(address))
        .map(without_surrounding_text)
}

fn is_web_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn without_surrounding_text(address: &str) -> &str {
    let mut open_brackets = 0usize;
    let end = address.find(|ch| match ch {
        '(' => {
            open_brackets += 1;
            false
        }
        ')' if open_brackets > 0 => {
            open_brackets -= 1;
            false
        }
        ')' | ']' => true,
        _ => false,
    });
    address
        .get(..end.unwrap_or(address.len()))
        .unwrap_or(address)
        .trim_end_matches(['.', ',', ';'])
}

pub(super) fn comparable(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .map(|ch| match ch {
                    '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{00ab}' | '\u{00bb}' => '"',
                    '\u{2018}' | '\u{2019}' | '\u{201a}' => '\'',
                    '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
                    other => other,
                })
                .flat_map(char::to_lowercase)
                .collect::<String>()
                .replace('\u{2026}', "...")
        })
        .collect::<Vec<_>>()
        .join(" ")
}
