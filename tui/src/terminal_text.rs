use std::collections::HashSet;

use serde_json::Value;

#[derive(Default)]
pub struct TerminalText {
    displayed: HashSet<String>,
}

impl TerminalText {
    pub fn push(&mut self, update: &Value) -> String {
        let id = update.get("messageId").and_then(Value::as_str);
        let Some(content) = update.get("content") else {
            return String::new();
        };
        let rendered = match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => text(content).map_or_else(String::new, |part| {
                part.chars().filter(|c| visible(*c)).collect()
            }),
            Some("agent_message") if id.is_some_and(|id| !self.displayed.contains(id)) => content
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(text)
                .flat_map(str::chars)
                .filter(|c| visible(*c))
                .collect(),
            _ => return String::new(),
        };
        if !rendered.is_empty()
            && let Some(id) = id
            && !self.displayed.contains(id)
        {
            self.displayed.insert(id.to_owned());
        }
        rendered
    }
}

fn text(block: &Value) -> Option<&str> {
    if block.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    block.get("text").and_then(Value::as_str)
}

fn visible(character: char) -> bool {
    !character.is_control() || character == '\t' || character == '\n'
}
