#[derive(Clone, Copy)]
pub struct SlashCommand {
    pub name: &'static str,
    pub description: &'static str,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/setup",
        description: "Open full-screen Setup Hub (Harnesses · Tiers · Models)",
    },
    SlashCommand {
        name: "/model",
        description: "Open fuzzy model picker (set session or harness default)",
    },
    SlashCommand {
        name: "/fusion",
        description: "Configure 1/2/3-tier Fusion (Lead / Middle / Worker)",
    },
    SlashCommand {
        name: "/tier",
        description: "Alias for /fusion tier orchestration setup",
    },
    SlashCommand {
        name: "/harnesses",
        description: "Manage local ACP harnesses, sync registry, probe models",
    },
    SlashCommand {
        name: "/config",
        description: "Open full-screen Setup & Config hub",
    },
    SlashCommand {
        name: "/switch",
        description: "Switch active harness with Semantic Handoff",
    },
    SlashCommand {
        name: "/resume",
        description: "Browse and resume a previous local session",
    },
    SlashCommand {
        name: "/sessions",
        description: "Alias for /resume session picker",
    },
    SlashCommand {
        name: "/new",
        description: "Start a fresh session in this workspace",
    },
    SlashCommand {
        name: "/clear",
        description: "Start a fresh session (alias for /new)",
    },
    SlashCommand {
        name: "/research",
        description: "Run structured /research with depth selection",
    },
    SlashCommand {
        name: "/login",
        description: "Run the active harness login flow",
    },
    SlashCommand {
        name: "/workers",
        description: "Toggle resizable live worker activity split pane",
    },
    SlashCommand {
        name: "/bridge",
        description: "Connect or disconnect remote-control bridge",
    },
    SlashCommand {
        name: "/cancel",
        description: "Cancel the currently running turn",
    },
    SlashCommand {
        name: "/help",
        description: "Show commands, keybindings, and mouse controls",
    },
    SlashCommand {
        name: "/quit",
        description: "Exit acpc cleanly",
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
