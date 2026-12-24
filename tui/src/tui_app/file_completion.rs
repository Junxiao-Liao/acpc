use acpc_core::workspace_files::{WorkspaceFileIndex, WorkspaceFileMatch, search_workspace_files};

pub type FileCandidate = WorkspaceFileMatch;

#[derive(Clone, Debug)]
pub struct AtToken {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

pub fn at_token_at_cursor(text: &str, cursor: usize) -> Option<AtToken> {
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let before = &text[..cursor];
    let word_start = before
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map(|(idx, ch)| idx + ch.len_utf8())
        .unwrap_or(0);
    let word = &before[word_start..];
    if !word.starts_with('@') {
        return None;
    }
    let word_end = cursor
        + text[cursor..]
            .char_indices()
            .find(|(_, ch)| ch.is_whitespace())
            .map(|(idx, _)| idx)
            .unwrap_or(text.len() - cursor);
    Some(AtToken {
        start: word_start,
        end: word_end,
        query: word[1..].to_owned(),
    })
}

pub fn match_files(
    query: &str,
    index: &WorkspaceFileIndex,
    limit: usize,
) -> Vec<FileCandidate> {
    search_workspace_files(index, query, limit)
}

pub fn accept_completion(text: &str, cursor: usize, path: &str) -> Option<(String, usize)> {
    let token = at_token_at_cursor(text, cursor)?;
    let mut result = String::with_capacity(text.len() + path.len() + 2);
    result.push_str(&text[..token.start]);
    result.push('@');
    result.push_str(path);
    result.push(' ');
    let cursor_after = result.len();
    result.push_str(text[token.end..].trim_start());
    Some((result, cursor_after))
}
