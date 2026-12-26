use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::strings::skills::FALLBACK_DESCRIPTION;

const FRONT_MATTER_BYTES: u64 = 64 * 1024;
const FIRST_LINE_CHARACTERS: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

pub async fn discover_skills_async(root: PathBuf) -> Vec<SkillSummary> {
    tokio::task::spawn_blocking(move || discover_skills(&root))
        .await
        .unwrap_or_default()
}

pub fn discover_skills(root: &Path) -> Vec<SkillSummary> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    folders.sort();
    let mut visited = HashSet::new();
    let mut skills: Vec<SkillSummary> = folders
        .iter()
        .filter_map(|folder| {
            let listed = folder.join("SKILL.md");
            std::fs::symlink_metadata(&listed).ok()?;
            let path = std::fs::canonicalize(&listed).unwrap_or(listed);
            let folder_name = folder.file_name()?.to_string_lossy().into_owned();
            visited
                .insert(path.clone())
                .then(|| summary(folder_name, path))
        })
        .collect();
    skills.sort_by(|left, right| left.name.cmp(&right.name));
    skills
}

fn summary(folder_name: String, path: PathBuf) -> SkillSummary {
    let start = start_of_file(&path).unwrap_or_default();
    let (front_matter, text) = split_front_matter(&start);
    let description = field(&front_matter, "description")
        .or_else(|| first_line_of(text))
        .unwrap_or_else(|| t!(FALLBACK_DESCRIPTION).to_string());
    SkillSummary {
        name: field(&front_matter, "name").unwrap_or(folder_name),
        description,
        path,
    }
}

fn start_of_file(path: &Path) -> std::io::Result<String> {
    let mut start = Vec::new();
    std::fs::File::open(path)?
        .take(FRONT_MATTER_BYTES)
        .read_to_end(&mut start)?;
    Ok(String::from_utf8_lossy(&start).into_owned())
}

fn split_front_matter(content: &str) -> (Vec<&str>, &str) {
    let Some(after_mark) = content
        .split_once('\n')
        .filter(|(first, _)| first.trim() == "---")
        .map(|(_, rest)| rest)
    else {
        return (Vec::new(), content);
    };
    let mut rest = after_mark;
    let mut lines = Vec::new();
    while let Some((line, next)) = rest.split_once('\n') {
        rest = next;
        if line.trim() == "---" {
            return (lines, rest);
        }
        lines.push(line);
    }
    (lines, rest)
}

fn field(front_matter: &[&str], name: &str) -> Option<String> {
    let start = front_matter.iter().position(|line| {
        line.strip_prefix(name)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    })?;
    let mut lines = front_matter.iter().skip(start);
    let first = lines.next()?.split_once(':')?.1.trim();
    let first = if starts_a_block(first) { "" } else { first };
    let value = lines
        .take_while(|line| line.trim().is_empty() || line.starts_with([' ', '\t']))
        .fold(first.to_owned(), |value, line| {
            format!("{value} {}", line.trim())
        });
    let value = value.trim().trim_matches(['"', '\'']).trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn starts_a_block(value: &str) -> bool {
    value.starts_with(['>', '|'])
        && value
            .chars()
            .skip(1)
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '+' | '-'))
}

fn first_line_of(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    Some(match line.char_indices().nth(FIRST_LINE_CHARACTERS) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or(line).trim_end()),
        None => line.to_owned(),
    })
}
