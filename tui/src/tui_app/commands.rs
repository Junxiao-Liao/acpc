#[derive(Clone, Copy)]
pub struct SlashCommand {
    pub name: &'static str,
    pub description: &'static str,
    pub completes_on_enter: bool,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/setup",
        description: "Harnesses, tiers, and models",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/model",
        description: "Select model",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/effort",
        description: "Change model effort",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/theme",
        description: "Switch terminal color theme",
        completes_on_enter: true,
    },
    SlashCommand {
        name: "/tiers",
        description: "Configure 1/2/3-tier harnesses",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/harnesses",
        description: "Add, edit, probe, or sync harnesses",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/switch",
        description: "Switch active harness",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/resume",
        description: "Resume a previous session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/new",
        description: "Start a new session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/login",
        description: "Run harness login",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/bridge",
        description: "Connect or disconnect remote bridge",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/copy",
        description: "Copy transcript text (count/turn)",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/fork",
        description: "Fork conversation into a new session",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/export",
        description: "Export transcript as Markdown",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/tree",
        description: "Conversation tree, rewind, and fork",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/rewind",
        description: "Alias for /tree",
        completes_on_enter: false,
    },
    SlashCommand {
        name: "/help",
        description: "Commands and keybindings",
        completes_on_enter: false,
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
