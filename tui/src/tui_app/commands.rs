#[derive(Clone, Copy)]
pub struct SlashCommand {
    pub name: &'static str,
    pub description: &'static str,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/connect",
        description: "Connect the current session",
    },
    SlashCommand {
        name: "/setup",
        description: "Harnesses, tiers, and models",
    },
    SlashCommand {
        name: "/model",
        description: "Select model",
    },
    SlashCommand {
        name: "/mode",
        description: "Change approval/execution mode (Shift+Tab)",
    },
    SlashCommand {
        name: "/effort",
        description: "Change model effort",
    },
    SlashCommand {
        name: "/theme",
        description: "Switch terminal color theme",
    },
    SlashCommand {
        name: "/tiers",
        description: "Configure 1/2/3-tier harnesses",
    },
    SlashCommand {
        name: "/harnesses",
        description: "Add, edit, probe, or sync harnesses",
    },
    SlashCommand {
        name: "/switch",
        description: "Switch active harness",
    },
    SlashCommand {
        name: "/import",
        description: "Import a native harness session",
    },
    SlashCommand {
        name: "/resume",
        description: "Resume a previous session",
    },
    SlashCommand {
        name: "/new",
        description: "Start a new session",
    },
    SlashCommand {
        name: "/research",
        description: "Run structured research",
    },
    SlashCommand {
        name: "/login",
        description: "Run harness login",
    },
    SlashCommand {
        name: "/workers",
        description: "Toggle workers pane",
    },
    SlashCommand {
        name: "/bridge",
        description: "Connect or disconnect remote bridge",
    },
    SlashCommand {
        name: "/cancel",
        description: "Cancel active turn",
    },
    SlashCommand {
        name: "/copy",
        description: "Copy transcript text (count/turn)",
    },
    SlashCommand {
        name: "/fork",
        description: "Fork conversation into a new session",
    },
    SlashCommand {
        name: "/export",
        description: "Export transcript as Markdown",
    },
    SlashCommand {
        name: "/tree",
        description: "Conversation tree, rewind, and fork",
    },
    SlashCommand {
        name: "/rewind",
        description: "Alias for /tree",
    },
    SlashCommand {
        name: "/help",
        description: "Commands and keybindings",
    },
    SlashCommand {
        name: "/quit",
        description: "Exit",
    },
];

pub fn match_slash_commands(input: &str) -> Vec<&'static SlashCommand> {
    if !input.starts_with('/') || input.contains(' ') || input.contains('\n') {
        return Vec::new();
    }
    let needle = input.to_ascii_lowercase();
    let mut exact_prefix = Vec::new();
    let mut contains = Vec::new();
    for cmd in SLASH_COMMANDS {
        if cmd.name.starts_with(&needle) {
            exact_prefix.push(cmd);
        } else if cmd.name.contains(needle.trim_start_matches('/'))
            || cmd
                .description
                .to_ascii_lowercase()
                .contains(needle.trim_start_matches('/'))
        {
            contains.push(cmd);
        }
    }
    exact_prefix.extend(contains);
    exact_prefix
}
