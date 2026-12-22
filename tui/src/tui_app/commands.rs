#[derive(Clone, Copy)]
pub struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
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
        description: "Connect, configure, and authenticate local ACP clients",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/tiers",
        aliases: &["/tier", "/fusion", "/model", "/effort"],
        description: "Configure 1/2/3-tier harnesses, models, and effort",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/theme",
        aliases: &[],
        description: "Switch terminal color theme",
        completes_on_enter: true,
    },
    SlashCommand {
        name: "/resume",
        aliases: &["/sessions"],
        description: "Resume a previous session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/new",
        aliases: &["/clear"],
        description: "Start a new session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/bridge",
        aliases: &[],
        description: "Configure persistent remote bridge",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/copy",
        aliases: &[],
        description: "Copy transcript text (last / code / all)",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/fork",
        aliases: &[],
        description: "Fork conversation into a new session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/export",
        aliases: &[],
        description: "Export transcript as Markdown",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/tree",
        aliases: &["/rewind"],
        description: "Browse conversation tree, rewind, or fork",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/help",
        aliases: &[],
        description: "Show commands and keybindings",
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
