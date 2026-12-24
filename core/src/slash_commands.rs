use acpc_protocol::capabilities::SessionCommand;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashCommandSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: Option<String>,
    pub input_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlashCommandSource {
    BuiltIn { index: usize },
    Harness { index: usize, harness: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashCommandMatch {
    pub source: SlashCommandSource,
    pub name: String,
    pub display_token: String,
    pub dispatch_text: String,
    pub matched_alias: Option<String>,
    pub aliases: Vec<String>,
    pub description: Option<String>,
    pub input_hint: Option<String>,
}

struct Candidate {
    source: SlashCommandSource,
    name: String,
    keys: Vec<String>,
    display_token: String,
    dispatch_text: String,
    aliases: Vec<String>,
    description: Option<String>,
    input_hint: Option<String>,
    order: usize,
    builtin: bool,
}

fn bare_name(value: &str) -> String {
    value.trim().trim_start_matches('/').to_ascii_lowercase()
}

fn token_name(value: &str) -> String {
    value.trim().trim_start_matches('/').to_owned()
}

fn is_boundary(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let Some(previous) = chars.get(index - 1) else {
        return true;
    };
    let Some(current) = chars.get(index) else {
        return false;
    };
    matches!(previous, '/' | '_' | '-' | '.' | ':' | ' ')
        || (previous.is_lowercase() && current.is_uppercase())
}

fn fuzzy_score(query: &str, key: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let query_chars: Vec<char> = query.chars().collect();
    let key_lower: Vec<char> = key.to_lowercase().chars().collect();
    let key_chars: Vec<char> = key.chars().collect();
    let mut positions = Vec::with_capacity(query_chars.len());
    let mut cursor = 0usize;
    for wanted in query_chars {
        let found = key_lower
            .get(cursor..)
            .and_then(|slice| slice.iter().position(|ch| *ch == wanted))
            .map(|offset| cursor + offset)?;
        cursor = found + 1;
        positions.push(found);
    }
    let mut gaps = 0i32;
    let mut consecutive = 0i32;
    let mut boundaries = 0i32;
    for (index, position) in positions.iter().enumerate() {
        if is_boundary(&key_chars, *position) {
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
    let contiguous = key.to_lowercase().contains(query);
    let mut score = 100i32
        + positions.first().copied().unwrap_or(0) as i32 * 4
        + gaps * 3
        + key_chars.len() as i32 / 12
        - consecutive * 8
        - boundaries * 10;
    if contiguous {
        score -= 35;
    }
    Some(score.max(1) as u32)
}

fn key_rank(query: &str, keys: &[String]) -> Option<(bool, u32, usize)> {
    let mut best: Option<(bool, u32, usize)> = None;
    for (key_index, key) in keys.iter().enumerate() {
        let candidate = if key.starts_with(query) {
            Some((true, key.len() as u32, key_index))
        } else {
            fuzzy_score(query, key).map(|score| (false, score, key_index))
        };
        if let Some(candidate) = candidate {
            let replace = best.as_ref().is_none_or(|current| {
                (candidate.0 && !current.0)
                    || (candidate.0 == current.0
                        && (candidate.1, candidate.2) < (current.1, current.2))
            });
            if replace {
                best = Some(candidate);
            }
        }
    }
    best
}

fn candidate_output(candidate: Candidate, key_index: usize) -> SlashCommandMatch {
    let matched_alias = if key_index == 0 {
        None
    } else {
        candidate.keys.get(key_index).map(|key| format!("/{key}"))
    };
    SlashCommandMatch {
        source: candidate.source,
        name: candidate.name,
        display_token: candidate.display_token,
        dispatch_text: candidate.dispatch_text,
        matched_alias,
        aliases: candidate.aliases,
        description: candidate.description,
        input_hint: candidate.input_hint,
    }
}

fn collect_builtin_names(builtins: &[SlashCommandSpec]) -> Vec<String> {
    let mut builtin_names = Vec::new();
    for spec in builtins {
        builtin_names.push(bare_name(&spec.name));
        builtin_names.extend(spec.aliases.iter().map(|alias| bare_name(alias)));
    }
    builtin_names
}

fn builtin_candidates(builtins: &[SlashCommandSpec]) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for (index, spec) in builtins.iter().enumerate() {
        let name = token_name(&spec.name);
        if name.is_empty() {
            continue;
        }
        let normalized = bare_name(&spec.name);
        let mut keys = vec![normalized];
        for alias in &spec.aliases {
            let alias_key = bare_name(alias);
            if !alias_key.is_empty() && !keys.contains(&alias_key) {
                keys.push(alias_key);
            }
        }
        candidates.push(Candidate {
            source: SlashCommandSource::BuiltIn { index },
            display_token: format!("/{name}"),
            dispatch_text: format!("/{name}"),
            name,
            keys,
            aliases: spec.aliases.clone(),
            description: spec.description.clone(),
            input_hint: spec.input_hint.clone(),
            order: index,
            builtin: true,
        });
    }
    candidates
}

fn harness_candidates(
    harness_commands: &[SessionCommand],
    harness: &str,
    builtin_names: &[String],
) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let mut seen_harness = Vec::new();
    for (index, command) in harness_commands.iter().enumerate() {
        let name = token_name(&command.name);
        if name.is_empty() {
            continue;
        }
        let normalized = bare_name(&command.name);
        if normalized.is_empty() || seen_harness.contains(&normalized) {
            continue;
        }
        seen_harness.push(normalized.clone());
        let collides = builtin_names.contains(&normalized);
        let mut keys = vec![normalized.clone()];
        if !harness.is_empty() {
            let qualified = format!("{}:{}", harness.to_lowercase(), normalized);
            if !keys.contains(&qualified) {
                keys.push(qualified);
            }
        }
        let display_name = if collides && !harness.is_empty() {
            format!("{harness}:{name}")
        } else {
            name.clone()
        };
        candidates.push(Candidate {
            source: SlashCommandSource::Harness {
                index,
                harness: harness.to_owned(),
            },
            display_token: format!("/{display_name}"),
            dispatch_text: format!("/{name}"),
            name,
            keys,
            aliases: Vec::new(),
            description: command.description.clone(),
            input_hint: command.input_hint.clone(),
            order: index,
            builtin: false,
        });
    }
    candidates
}

pub fn match_slash_commands(
    input: &str,
    builtins: &[SlashCommandSpec],
    harness_commands: &[SessionCommand],
    harness_slug: &str,
) -> Vec<SlashCommandMatch> {
    if !input.starts_with('/') || input.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let query = input.trim_start_matches('/').to_lowercase();
    let harness = harness_slug.trim().trim_start_matches('/');
    let builtin_names = collect_builtin_names(builtins);
    let mut candidates = builtin_candidates(builtins);
    candidates.extend(harness_candidates(
        harness_commands,
        harness,
        &builtin_names,
    ));
    if query.is_empty() {
        return candidates
            .into_iter()
            .map(|candidate| candidate_output(candidate, 0))
            .collect();
    }
    let mut ranked = Vec::new();
    for candidate in candidates {
        let Some((prefix, score, key_index)) = key_rank(&query, &candidate.keys) else {
            continue;
        };
        let category = if prefix && candidate.builtin {
            0u8
        } else if prefix {
            1u8
        } else {
            2u8
        };
        ranked.push((
            category,
            score,
            !candidate.builtin,
            candidate.order,
            key_index,
            candidate,
        ));
    }
    ranked.sort_by_key(|(category, score, harness_after, order, key_index, _)| {
        (*category, *score, *harness_after, *key_index, *order)
    });
    ranked
        .into_iter()
        .map(|(_, _, _, _, key_index, candidate)| candidate_output(candidate, key_index))
        .collect()
}

pub fn harness_qualified_command(input: &str, harness_slug: &str) -> Option<String> {
    let trimmed = input.trim_end();
    if !trimmed.starts_with('/') {
        return None;
    }
    let harness = harness_slug.trim().trim_start_matches('/');
    if harness.is_empty() {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let token = parts.next().unwrap_or("");
    let args = parts.next().unwrap_or("").trim_start();
    let bare = token.trim_start_matches('/');
    let prefix = format!("{}:", harness.to_lowercase());
    if !bare.to_lowercase().starts_with(&prefix) {
        return None;
    }
    let command = bare[prefix.len()..].trim_start_matches('/');
    if command.is_empty() {
        return None;
    }
    let mut output = format!("/{command}");
    if !args.is_empty() {
        output.push(' ');
        output.push_str(args);
    }
    Some(output)
}
