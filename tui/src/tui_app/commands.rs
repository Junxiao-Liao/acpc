use crate::strings::commands;

#[derive(Clone, Copy)]
pub struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description_key: &'static str,
    pub completes_on_enter: bool,
}

#[derive(Clone, Copy)]
pub struct SlashMatch {
    pub command: &'static SlashCommand,
    pub matched_alias: Option<&'static str>,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/connect",
        aliases: &["/harnesses", "/login"],
        description_key: commands::DESCRIPTION_CONNECT,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/tiers",
        aliases: &["/tier", "/fusion", "/model", "/effort"],
        description_key: commands::DESCRIPTION_TIERS,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/theme",
        aliases: &[],
        description_key: commands::DESCRIPTION_THEME,
        completes_on_enter: true,
    },
    SlashCommand {
        name: "/resume",
        aliases: &["/sessions"],
        description_key: commands::DESCRIPTION_RESUME,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/new",
        aliases: &["/clear"],
        description_key: commands::DESCRIPTION_NEW,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/bridge",
        aliases: &[],
        description_key: commands::DESCRIPTION_BRIDGE,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/copy",
        aliases: &[],
        description_key: commands::DESCRIPTION_COPY,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/fork",
        aliases: &[],
        description_key: commands::DESCRIPTION_FORK,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/export",
        aliases: &[],
        description_key: commands::DESCRIPTION_EXPORT,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/tree",
        aliases: &["/rewind"],
        description_key: commands::DESCRIPTION_TREE,
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/help",
        aliases: &[],
        description_key: commands::DESCRIPTION_HELP,
        completes_on_enter: false,
    },
];

pub fn resolve_slash_command(token: &str) -> Option<&'static SlashCommand> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    SLASH_COMMANDS.iter().find(|cmd| {
        cmd.name.eq_ignore_ascii_case(token)
            || cmd
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(token))
    })
}

pub fn match_slash_commands(input: &str) -> Vec<SlashMatch> {
    if !input.starts_with('/') || input.contains(' ') || input.contains('\n') {
        return Vec::new();
    }
    let needle = input.to_ascii_lowercase();
    let bare = needle.trim_start_matches('/');
    let matches = collect_matches(&needle, true);
    if !matches.is_empty() || bare.is_empty() {
        return matches;
    }
    collect_matches(bare, false)
}

fn collect_matches(needle: &str, prefix: bool) -> Vec<SlashMatch> {
    let mut matches: Vec<SlashMatch> = Vec::new();
    let hit = |text: &str| {
        if prefix {
            text.to_ascii_lowercase().starts_with(needle)
        } else {
            text.to_ascii_lowercase().contains(needle)
        }
    };
    for cmd in SLASH_COMMANDS {
        if hit(cmd.name) {
            matches.push(SlashMatch {
                command: cmd,
                matched_alias: None,
            });
        }
    }
    for cmd in SLASH_COMMANDS {
        if matches.iter().any(|m| m.command.name == cmd.name) {
            continue;
        }
        if let Some(alias) = cmd.aliases.iter().find(|alias| hit(alias)) {
            matches.push(SlashMatch {
                command: cmd,
                matched_alias: Some(alias),
            });
        }
    }
    matches
}
