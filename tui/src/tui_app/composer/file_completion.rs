use acpc_core::workspace_files::{WorkspaceFileMatch, search_workspace_files};

use crate::tui_app::state::composer::ComposerState;

pub(crate) const MOST_FILE_MATCHES: usize = 200;

pub(crate) struct FileMatches {
    query: String,
    files: Vec<WorkspaceFileMatch>,
}

#[derive(Clone, Debug)]
pub(crate) struct AtToken {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

pub(crate) fn at_token_at_cursor(text: &str, cursor: usize) -> Option<AtToken> {
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let before = &text[..cursor];
    let word_start = before
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(idx, ch)| idx + ch.len_utf8());
    let word = &before[word_start..];
    if !word.starts_with('@') {
        return None;
    }
    let word_end = cursor
        + text[cursor..]
            .char_indices()
            .find(|(_, ch)| ch.is_whitespace())
            .map_or(text.len() - cursor, |(idx, _)| idx);
    Some(AtToken {
        start: word_start,
        end: word_end,
        query: word[1..].to_owned(),
    })
}

pub(crate) fn refresh_file_matches(composer: &mut ComposerState) {
    let token = at_token_at_cursor(composer.editor.text(), composer.editor.cursor());
    let Some((AtToken { query, .. }, index)) = token.zip(composer.file_index.as_ref()) else {
        composer.file_matches = None;
        return;
    };
    if composer
        .file_matches
        .as_ref()
        .is_none_or(|found| found.query != query)
    {
        let files = search_workspace_files(index, &query, MOST_FILE_MATCHES);
        composer.file_matches = Some(FileMatches { query, files });
    }
}

pub(crate) fn matching_files<'a>(
    composer: &'a ComposerState,
    query: &str,
) -> &'a [WorkspaceFileMatch] {
    composer
        .file_matches
        .as_ref()
        .filter(|found| found.query == query)
        .map_or(&[], |found| &found.files)
}

pub(crate) fn reading_file_names(composer: &ComposerState) -> bool {
    composer.file_index_loading && composer.file_index_loaded_at.is_none()
}

pub(crate) fn searches_only_some_files(composer: &ComposerState) -> bool {
    let index = composer.file_index.as_ref();
    composer.file_index_loaded_at.is_some() && index.is_some_and(|index| index.truncated)
}

pub(crate) fn accept_completion(text: &str, cursor: usize, path: &str) -> Option<(String, usize)> {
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
