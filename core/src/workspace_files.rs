use std::cmp::Ordering;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use tokio_util::sync::CancellationToken;

const MAX_WORKSPACE_SCAN_ENTRIES: usize = 500_000;
const LONGEST_QUERY: usize = 1024;

const HEAVY_DIRECTORIES: &[&str] = &["target", "node_modules", "dist", "build", "__pycache__"];
const PRUNED_DIRECTORIES: &[&str] = &[".git", ".hg", ".svn"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceFileEntry {
    pub path: String,
    pub deprioritized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceFileIndex {
    pub entries: Vec<WorkspaceFileEntry>,
    pub truncated: bool,
    pub visited: usize,
}

pub struct WorkspaceScanEnd {
    pub truncated: bool,
    pub visited: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceFileMatch {
    pub path: String,
    pub deprioritized: bool,
}

struct IgnoreNode {
    matcher: Gitignore,
    parent: Option<Rc<IgnoreNode>>,
}

struct ScanDirectory {
    path: PathBuf,
    deprioritized: bool,
    ignores: Option<Rc<IgnoreNode>>,
}

fn load_ignore_file(dir: &Path, parent: Option<Rc<IgnoreNode>>) -> Option<Rc<IgnoreNode>> {
    let path = dir.join(".gitignore");
    if !path.is_file() {
        return parent;
    }
    let mut builder = GitignoreBuilder::new(dir);
    let _ = builder.add(&path);
    match builder.build() {
        Ok(matcher) => Some(Rc::new(IgnoreNode { matcher, parent })),
        Err(_) => parent,
    }
}

fn ignored_by_chain(chain: Option<&Rc<IgnoreNode>>, path: &Path, is_dir: bool) -> bool {
    let mut node = chain;
    while let Some(current) = node {
        let decision = current.matcher.matched(path, is_dir);
        if decision.is_ignore() {
            return true;
        }
        if decision.is_whitelist() {
            return false;
        }
        node = current.parent.as_ref();
    }
    false
}

fn normalized_relative_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let value = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    (!value.is_empty()).then_some(value)
}

pub fn find_workspace_files(
    root: &Path,
    cancellation: &CancellationToken,
    mut found: impl FnMut(WorkspaceFileEntry),
) -> std::io::Result<WorkspaceScanEnd> {
    let root = dunce::canonicalize(root)?;
    let mut normal = VecDeque::new();
    let mut low_priority = VecDeque::new();
    normal.push_back(ScanDirectory {
        path: root.clone(),
        deprioritized: false,
        ignores: None,
    });
    let mut visited = 0usize;
    let mut truncated = false;
    'scan: while let Some(directory) = normal.pop_front().or_else(|| low_priority.pop_front()) {
        if cancellation.is_cancelled() || visited >= MAX_WORKSPACE_SCAN_ENTRIES {
            truncated = true;
            break;
        }
        let ignores = load_ignore_file(&directory.path, directory.ignores.clone());
        let read_dir = match fs::read_dir(&directory.path) {
            Ok(read_dir) => read_dir,
            Err(error) if directory.path == root => return Err(error),
            Err(_) => continue,
        };
        let mut children = read_dir.flatten().collect::<Vec<_>>();
        children.sort_by_key(std::fs::DirEntry::file_name);
        for (child_index, child) in children.iter().enumerate() {
            if child_index % 64 == 0 && cancellation.is_cancelled() {
                truncated = true;
                break 'scan;
            }
            if visited >= MAX_WORKSPACE_SCAN_ENTRIES {
                truncated = true;
                break 'scan;
            }
            visited += 1;
            let Ok(file_type) = child.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let is_dir = file_type.is_dir();
            let is_file = file_type.is_file();
            if !is_dir && !is_file {
                continue;
            }
            let name = child.file_name().to_string_lossy().into_owned();
            if is_dir && PRUNED_DIRECTORIES.contains(&name.as_str()) {
                continue;
            }
            let path = child.path();
            let ignored = ignored_by_chain(ignores.as_ref(), &path, is_dir);
            let heavy = is_dir && HEAVY_DIRECTORIES.contains(&name.as_str());
            let deprioritized = directory.deprioritized || ignored || heavy;
            if is_file {
                if let Some(relative) = normalized_relative_path(&root, &path) {
                    found(WorkspaceFileEntry {
                        path: relative,
                        deprioritized,
                    });
                }
                continue;
            }
            let next = ScanDirectory {
                path,
                deprioritized,
                ignores: ignores.clone(),
            };
            if deprioritized {
                low_priority.push_back(next);
            } else {
                normal.push_back(next);
            }
        }
    }
    if !normal.is_empty() || !low_priority.is_empty() {
        truncated = true;
    }
    Ok(WorkspaceScanEnd { truncated, visited })
}

fn path_boundary(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let Some(previous) = chars.get(index - 1) else {
        return true;
    };
    let Some(current) = chars.get(index) else {
        return false;
    };
    matches!(previous, '/' | '_' | '-' | '.' | ' ')
        || (previous.is_lowercase() && current.is_uppercase())
}

fn find_char(
    key_lower: &[char],
    key_chars: &[char],
    wanted: char,
    start: usize,
    prefer_boundary: bool,
) -> Option<usize> {
    let mut first = None;
    let mut boundary = None;
    for (offset, ch) in key_lower.get(start..)?.iter().enumerate() {
        let index = start + offset;
        if *ch != wanted {
            continue;
        }
        if first.is_none() {
            first = Some(index);
        }
        if path_boundary(key_chars, index) {
            boundary = Some(index);
            break;
        }
        if first.is_some_and(|position| index >= position + 10) {
            break;
        }
    }
    if prefer_boundary {
        boundary.or(first)
    } else {
        first.or(boundary)
    }
}

fn lacks_a_character(query_chars: &[char], path: &str) -> bool {
    let mut characters = path
        .bytes()
        .map(|byte| char::from(byte.to_ascii_lowercase()));
    path.is_ascii()
        && !query_chars
            .iter()
            .all(|wanted| characters.any(|character| character == *wanted))
}

fn fuzzy_path_score(query_lower: &str, query_chars: &[char], path: &str) -> Option<i32> {
    if query_chars.is_empty() {
        let depth = path.matches('/').count() as i32;
        return Some(120 - path.chars().count() as i32 / 8 - depth * 3);
    }
    if lacks_a_character(query_chars, path) {
        return None;
    }
    let key_lower: Vec<char> = path.to_lowercase().chars().collect();
    let key_chars: Vec<char> = path.chars().collect();
    let mut positions = Vec::with_capacity(query_chars.len());
    let mut cursor = 0usize;
    for (index, wanted) in query_chars.iter().copied().enumerate() {
        let position = find_char(&key_lower, &key_chars, wanted, cursor, index == 0)?;
        positions.push(position);
        cursor = position + 1;
    }
    let mut gaps = 0i32;
    let mut consecutive = 0i32;
    let mut boundaries = 0i32;
    for (index, position) in positions.iter().enumerate() {
        if path_boundary(&key_chars, *position) {
            boundaries += 1;
        }
        if let Some(previous) = index.checked_sub(1).and_then(|prev| positions.get(prev)) {
            let distance = position.saturating_sub(*previous);
            if distance == 1 {
                consecutive += 1;
            } else {
                gaps += distance as i32 - 1;
            }
        }
    }
    let contiguous = path.to_lowercase().contains(query_lower);
    let mut score = 180 + boundaries * 28 + consecutive * 18
        - positions.first().copied().unwrap_or(0) as i32 * 4
        - gaps * 3
        - key_chars.len() as i32 / 10;
    if contiguous {
        score += 140;
    }
    Some(score)
}

pub fn workspace_probe_seed(query: &str) -> &str {
    if query.ends_with('/') {
        return query.trim_end_matches('/');
    }
    match query.rfind('/') {
        Some(index) => &query[..index],
        None => "",
    }
}

pub fn search_workspace_files(
    index: &WorkspaceFileIndex,
    query: &str,
    limit: usize,
) -> Vec<WorkspaceFileMatch> {
    if limit == 0 || query.chars().nth(LONGEST_QUERY).is_some() {
        return Vec::new();
    }
    let query = query
        .strip_prefix("./")
        .or_else(|| query.strip_prefix('/'))
        .unwrap_or(query);
    let probe = workspace_probe_seed(query);
    let query_lower = query.to_lowercase();
    let query_chars: Vec<char> = query_lower.chars().collect();
    let mut matches = Vec::new();
    for entry in &index.entries {
        let Some(mut score) = fuzzy_path_score(&query_lower, &query_chars, &entry.path) else {
            continue;
        };
        if !probe.is_empty()
            && (entry.path.starts_with(&format!("{probe}/")) || entry.path == probe)
        {
            score += 180;
        }
        if entry.deprioritized {
            score -= 180;
        }
        matches.push((score, entry));
    }
    if matches.len() > limit {
        matches.select_nth_unstable_by(limit, better_first);
        matches.truncate(limit);
    }
    matches.sort_unstable_by(better_first);
    matches
        .into_iter()
        .map(|(_, entry)| WorkspaceFileMatch {
            path: entry.path.clone(),
            deprioritized: entry.deprioritized,
        })
        .collect()
}

fn better_first(
    (left_score, left): &(i32, &WorkspaceFileEntry),
    (right_score, right): &(i32, &WorkspaceFileEntry),
) -> Ordering {
    right_score
        .cmp(left_score)
        .then_with(|| left.path.len().cmp(&right.path.len()))
        .then_with(|| left.path.cmp(&right.path))
}
