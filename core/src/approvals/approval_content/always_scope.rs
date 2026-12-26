use super::size_limit::limited_line;
use crate::approvals::permission_request::SessionGrantKey;

const PLAIN_ALWAYS_WORDS: [&str; 12] = [
    "allow", "always", "approve", "accept", "and", "for", "this", "session", "yes", "permit", "ok",
    "remember",
];

pub(in crate::approvals) fn always_applies_to(
    grant: &SessionGrantKey,
    harness_option: Option<&str>,
) -> Option<String> {
    let scope = match grant {
        SessionGrantKey::McpTool { server, tool } => format!("{server} · {tool}"),
        SessionGrantKey::CommandPrefix {
            executable,
            subcommand,
        } => match subcommand {
            Some(subcommand) => format!("{executable} {subcommand} …"),
            None => format!("{executable} …"),
        },
        SessionGrantKey::ToolKind { tool_name, .. } => tool_name.clone(),
        SessionGrantKey::PublicWebPages => return None,
    };
    let harness_scope = harness_option.filter(|name| says_more_than(&scope, name));
    Some(limited_line(&match harness_scope {
        Some(harness_scope) => format!("{scope} · {harness_scope}"),
        None => scope,
    }))
}

fn says_more_than(scope: &str, name: &str) -> bool {
    let named = words(name)
        .filter(|word| !PLAIN_ALWAYS_WORDS.contains(&word.as_str()))
        .collect::<Vec<_>>();
    !named.is_empty() && named != words(scope).collect::<Vec<_>>()
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}
