use std::path::{Path, PathBuf};

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::strings::skills::FALLBACK_DESCRIPTION;


const MAX_SKILL_BYTES: u64 = 128 * 1024;
const MAX_SKILLS: usize = 64;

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
    let Ok(canonical_root) = std::fs::canonicalize(root) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&canonical_root) else {
        return Vec::new();
    };
    let mut skills = Vec::new();
    for entry in entries.flatten() {
        if skills.len() >= MAX_SKILLS {
            break;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let skill_file = path.join("SKILL.md");
        let Ok(canonical_file) = std::fs::canonicalize(&skill_file) else {
            continue;
        };
        if !canonical_file.starts_with(&canonical_root) {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&canonical_file) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_SKILL_BYTES {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&canonical_file) else {
            continue;
        };
        let fallback_name = entry.file_name().to_string_lossy().into_owned();
        let (name, description) = parse_frontmatter(&content, &fallback_name);
        skills.push(SkillSummary {
            name,
            description,
            path: canonical_file,
        });
    }
    skills.sort_by(|left, right| left.name.cmp(&right.name));
    skills
}

fn parse_frontmatter(content: &str, fallback_name: &str) -> (String, String) {
    let mut name = fallback_name.to_owned();
    let mut description = String::new();
    let mut lines = content.lines();
    if lines.next().map(str::trim) == Some("---") {
        for line in lines {
            let trimmed = line.trim();
            if trimmed == "---" {
                break;
            }
            if let Some(value) = trimmed.strip_prefix("name:") {
                let candidate = value.trim().trim_matches('"').trim_matches('\'');
                if !candidate.is_empty() {
                    name = candidate.to_owned();
                }
            } else if let Some(value) = trimmed.strip_prefix("description:") {
                let candidate = value.trim().trim_matches('"').trim_matches('\'');
                if !candidate.is_empty() {
                    description = candidate.to_owned();
                }
            }
        }
    }
    if description.is_empty() {
        let fallback = t!(FALLBACK_DESCRIPTION).to_string();
        description = content
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#') && *line != "---")
            .unwrap_or(fallback.as_str())
            .chars()
            .take(160)
            .collect();
    }
    (name, description)
}
