use std::collections::{HashSet, VecDeque};

use acpc_protocol::orchestration::{PassageOrigin, ResearchActivityKind};
use serde_json::Value;

use crate::approvals::addresses_in;
use crate::orchestration::permission::{is_delegation_mcp_tool_call, tool_command_text};

const TEXT_LIMIT_BYTES: usize = 4 * 1024 * 1024;
const URL_LIMIT: usize = 2000;
const ACTIVITY_LIMIT: usize = 300;
const ACTIVITY_TEXT_LIMIT_BYTES: usize = 200;

#[derive(Default)]
pub(super) struct SeenByTools {
    own_calls: HashSet<String>,
    calls: VecDeque<SeenCall>,
    urls: VecDeque<String>,
    pub(super) searches: usize,
    pub(super) pages: usize,
}

struct SeenCall {
    id: String,
    request: Option<WebRequest>,
    counted: bool,
    output: String,
    chunks: String,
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
        let shown = text_leaves(update);
        for url in shown.iter().flat_map(|text| web_addresses(text)) {
            self.remember_url(url);
        }
        self.remember_output(&id, update)
    }

    pub(super) fn origin(&self, url: &str, excerpt: &str) -> PassageOrigin {
        let excerpt = comparable(excerpt);
        if self.calls.iter().any(|call| {
            call.output.contains(&excerpt) || comparable(&call.chunks).contains(&excerpt)
        }) {
            PassageOrigin::ToolOutput
        } else if self.urls.iter().any(|seen| seen == page_address(url)) {
            PassageOrigin::ToolUrl
        } else {
            PassageOrigin::Unseen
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

    fn remember_output(&mut self, id: &str, update: &Value) -> Option<WebActivity> {
        let known = self.calls.iter().position(|call| call.id == id);
        let mut call = known
            .and_then(|index| self.calls.remove(index))
            .unwrap_or_else(|| SeenCall {
                id: id.to_owned(),
                request: None,
                counted: false,
                output: String::new(),
                chunks: String::new(),
            });
        if call.request.is_none() {
            call.request = web_request(update);
        }
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call_content_chunk") {
            for text in update.get("content").map_or_default(text_leaves) {
                call.chunks.push_str(text);
            }
        } else {
            let output = ["content", "rawOutput"]
                .into_iter()
                .filter_map(|part| update.get(part))
                .flat_map(text_leaves)
                .collect::<Vec<_>>()
                .join("\n");
            if !output.is_empty() {
                call.output = comparable(&output);
            }
        }
        let completed = update.get("status").and_then(Value::as_str) == Some("completed");
        let request = call
            .request
            .clone()
            .filter(|_| completed && !std::mem::replace(&mut call.counted, completed));
        self.calls.push_back(call);
        self.forget_oldest_output();
        request.and_then(|request| self.count(id, request))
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
        let mut size: usize = self
            .calls
            .iter()
            .map(|call| call.output.len() + call.chunks.len())
            .sum();
        while size > TEXT_LIMIT_BYTES
            && let Some(oldest) = self.calls.pop_front()
        {
            size -= oldest.output.len() + oldest.chunks.len();
        }
    }
}

pub(super) fn page_address(url: &str) -> &str {
    url.split('#').next().unwrap_or(url).trim_end_matches('/')
}

fn is_own_tool(update: &Value) -> bool {
    is_delegation_mcp_tool_call(update, &Value::Null)
        || tool_command_text(update)
            .is_some_and(|command| command.contains("acpc-worker") || command.contains(" _worker "))
}

fn web_request(update: &Value) -> Option<WebRequest> {
    let changes_files = matches!(
        update.get("kind").and_then(Value::as_str),
        Some("edit" | "delete" | "move")
    );
    let input = update.get("rawInput").filter(|_| !changes_files)?;
    let request = |kind, text: &str| WebRequest {
        kind,
        text: one_line(text),
    };
    if let Some(url) = text_leaves(input)
        .into_iter()
        .find_map(|text| web_addresses(text).next())
    {
        return Some(request(ResearchActivityKind::Page, url));
    }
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
        Value::Object(map) => map.values().flat_map(text_leaves).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

fn web_addresses(text: &str) -> impl Iterator<Item = &str> {
    addresses_in(text)
        .filter(|address| address.starts_with("https://") || address.starts_with("http://"))
        .map(without_surrounding_text)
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

fn comparable(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .map(|ch| match ch {
                    '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{00ab}' | '\u{00bb}' => '"',
                    '\u{2018}' | '\u{2019}' | '\u{201a}' => '\'',
                    other => other,
                })
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
