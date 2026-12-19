use serde_json::Value;

pub(crate) const TOOL_OUTPUT_CAP: usize = 64 * 1024;

pub(crate) struct ToolDetailPatch {
    pub kind: Option<String>,
    pub input: Option<String>,
    pub output_append: Option<String>,
    pub output_replace: Option<String>,
    pub exit_code: Option<i32>,
}

pub(crate) fn patch_from_update(update: &Value) -> ToolDetailPatch {
    let kind = update
        .get("kind")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let input = update
        .get("rawInput")
        .or_else(|| update.get("input"))
        .and_then(format_input);
    let mut output_replace = None;
    if let Some(text) = update
        .get("rawOutput")
        .and_then(|output| output.get("output"))
        .and_then(Value::as_str)
    {
        output_replace = Some(text.to_owned());
    } else if let Some(text) = update.get("rawOutput").and_then(Value::as_str) {
        output_replace = Some(text.to_owned());
    }
    if output_replace.is_none()
        && let Some(content) = update.get("content")
    {
        output_replace = content_text(content);
    }
    let exit_code = update
        .get("rawOutput")
        .and_then(|output| output.get("exitCode"))
        .or_else(|| update.get("exitCode"))
        .or_else(|| update.get("exit_code"))
        .and_then(Value::as_i64)
        .map(|code| code as i32);
    ToolDetailPatch {
        kind,
        input,
        output_append: None,
        output_replace,
        exit_code,
    }
}

pub(crate) fn patch_from_chunk(update: &Value) -> ToolDetailPatch {
    let text = update
        .get("content")
        .and_then(content_text)
        .or_else(|| {
            update
                .get("output")
                .and_then(|output| {
                    output
                        .get("output")
                        .and_then(Value::as_str)
                        .or_else(|| output.as_str())
                })
                .map(str::to_owned)
        })
        .or_else(|| {
            update
                .get("chunk")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    ToolDetailPatch {
        kind: None,
        input: None,
        output_append: text,
        output_replace: None,
        exit_code: None,
    }
}

pub(crate) fn chunk_call_id(update: &Value) -> Option<String> {
    update
        .get("toolCallId")
        .or_else(|| update.get("tool_call_id"))
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn content_text(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    if let Some(items) = content.as_array() {
        let mut combined = String::new();
        for item in items {
            let piece = item
                .get("text")
                .and_then(Value::as_str)
                .or_else(|| item.get("content").and_then(Value::as_str));
            if let Some(piece) = piece {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(piece);
            }
        }
        if !combined.is_empty() {
            return Some(combined);
        }
    }
    None
}

fn format_input(input: &Value) -> Option<String> {
    if input.is_null() {
        return None;
    }
    if let Some(text) = input.as_str() {
        return Some(text.to_owned());
    }
    let compact = serde_json::to_string(input).unwrap_or_default();
    if compact.is_empty() || compact == "{}" || compact == "null" {
        return None;
    }
    Some(pretty_json(input))
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| String::new())
}

pub(crate) fn append_bounded(output: &mut String, addition: &str) {
    if addition.is_empty() {
        return;
    }
    if output.len() >= TOOL_OUTPUT_CAP {
        return;
    }
    let remaining = TOOL_OUTPUT_CAP - output.len();
    if addition.len() <= remaining {
        output.push_str(addition);
    } else {
        let mut end = remaining;
        while end > 0 && !addition.is_char_boundary(end) {
            end -= 1;
        }
        output.push_str(&addition[..end]);
    }
}

pub(crate) fn replace_bounded(output: &mut String, replacement: &str) {
    output.clear();
    append_bounded(output, replacement);
}
