use std::path::Path;

#[derive(Clone, Debug)]
pub struct FileCandidate {
    pub path: String,
    pub score: usize,
}

#[derive(Clone, Debug)]
pub struct AtToken {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

pub fn at_token_at_cursor(text: &str, cursor: usize) -> Option<AtToken> {
    let cursor = cursor.min(text.len());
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

pub fn scan_workspace(root: &Path, cap: usize) -> Vec<String> {
    let mut entries = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git" && name != "target" && name != "node_modules"
        })
        .build();
    for entry in walker.flatten() {
        if entries.len() >= cap {
            break;
        }
        if entry.file_type().is_some_and(|kind| kind.is_file())
            && let Ok(relative) = entry.path().strip_prefix(root)
        {
            entries.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    entries
}

pub fn match_files(query: &str, entries: &[String], limit: usize) -> Vec<FileCandidate> {
    let needle = query.to_ascii_lowercase();
    let mut candidates: Vec<FileCandidate> = entries
        .iter()
        .filter_map(|path| score_candidate(&needle, path))
        .collect();
    candidates.sort_by(|a, b| {
        a.score
            .cmp(&b.score)
            .then_with(|| a.path.len().cmp(&b.path.len()))
            .then_with(|| a.path.cmp(&b.path))
    });
    candidates.truncate(limit);
    candidates
}

fn score_candidate(needle: &str, path: &str) -> Option<FileCandidate> {
    if needle.is_empty() {
        return Some(FileCandidate {
            path: path.to_owned(),
            score: 4,
        });
    }
    let lower = path.to_ascii_lowercase();
    let filename = lower.rsplit('/').next().unwrap_or(&lower);
    let score = if filename == needle {
        0
    } else if filename.starts_with(needle) {
        1
    } else if lower.starts_with(needle) {
        2
    } else if lower.contains(needle) {
        3
    } else {
        return None;
    };
    Some(FileCandidate {
        path: path.to_owned(),
        score,
    })
}

pub fn accept_completion(text: &str, cursor: usize, path: &str) -> Option<(String, usize)> {
    let token = at_token_at_cursor(text, cursor)?;
    let mut result = String::with_capacity(text.len() + path.len() + 2);
    result.push_str(&text[..token.start]);
    result.push('@');
    result.push_str(path);
    result.push(' ');
    let cursor_after = result.len();
    result.push_str(&text[token.end..]);
    Some((result, cursor_after))
}
