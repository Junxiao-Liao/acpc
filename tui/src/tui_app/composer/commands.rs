use acpc_core::research::RESEARCH_COMMAND;
use acpc_core::slash_commands::{
    self, SlashCommandMatch as UnifiedSlashMatch, SlashCommandSource, SlashCommandSpec,
};
use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;

use crate::strings::commands;

#[derive(Clone, Copy)]
pub(crate) struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description_key: &'static str,
    pub completes_on_enter: bool,
    pub accepts_args: bool,
    pub input_hint_key: Option<&'static str>,
}

#[derive(Clone)]
pub(crate) struct SlashMatch {
    pub unified: UnifiedSlashMatch,
    pub command: Option<&'static SlashCommand>,
}

impl SlashMatch {
    pub(crate) fn fills_on_enter(&self) -> bool {
        self.command
            .is_some_and(|command| command.completes_on_enter)
            || self.unified.input_hint.is_some()
    }

    pub(crate) fn insert_text(&self) -> String {
        format!("{} ", self.unified.display_token)
    }
}

pub(crate) const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/connect",
        aliases: &["/harnesses", "/login"],
        description_key: commands::DESCRIPTION_CONNECT,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/tiers",
        aliases: &["/tier", "/fusion", "/model", "/effort"],
        description_key: commands::DESCRIPTION_TIERS,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: RESEARCH_COMMAND,
        aliases: &[],
        description_key: commands::DESCRIPTION_RESEARCH,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: Some(commands::HINT_RESEARCH),
    },
    SlashCommand {
        name: "/theme",
        aliases: &[],
        description_key: commands::DESCRIPTION_THEME,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/resume",
        aliases: &["/sessions"],
        description_key: commands::DESCRIPTION_RESUME,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/new",
        aliases: &["/clear"],
        description_key: commands::DESCRIPTION_NEW,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/bridge",
        aliases: &[],
        description_key: commands::DESCRIPTION_BRIDGE,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/copy",
        aliases: &[],
        description_key: commands::DESCRIPTION_COPY,
        completes_on_enter: false,
        accepts_args: true,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/fork",
        aliases: &[],
        description_key: commands::DESCRIPTION_FORK,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/export",
        aliases: &[],
        description_key: commands::DESCRIPTION_EXPORT,
        completes_on_enter: false,
        accepts_args: true,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/tree",
        aliases: &["/rewind"],
        description_key: commands::DESCRIPTION_TREE,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
    SlashCommand {
        name: "/help",
        aliases: &[],
        description_key: commands::DESCRIPTION_HELP,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
    },
];

pub(crate) fn resolve_slash_command(token: &str) -> Option<&'static SlashCommand> {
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

fn builtin_specs() -> Vec<SlashCommandSpec> {
    SLASH_COMMANDS
        .iter()
        .map(|command| SlashCommandSpec {
            name: command.name.to_owned(),
            aliases: command
                .aliases
                .iter()
                .map(|alias| (*alias).to_owned())
                .collect(),
            description: Some(t!(command.description_key).into_owned()),
            input_hint: command.input_hint_key.map(|key| t!(key).into_owned()),
        })
        .collect()
}

pub(crate) fn match_slash_commands(
    input: &str,
    controls: &SessionControls,
    harness: &str,
) -> Vec<SlashMatch> {
    slash_commands::match_slash_commands(input, &builtin_specs(), &controls.commands, harness)
        .into_iter()
        .map(|unified| {
            let command = match &unified.source {
                SlashCommandSource::BuiltIn { index } => SLASH_COMMANDS.get(*index),
                SlashCommandSource::Harness { .. } => None,
            };
            SlashMatch { unified, command }
        })
        .collect()
}

pub(crate) fn visible_slash_matches(
    input: &str,
    controls: &SessionControls,
    harness: &str,
    dismissed: Option<&str>,
) -> Vec<SlashMatch> {
    if dismissed == Some(input) {
        return Vec::new();
    }
    match_slash_commands(input, controls, harness)
}

pub(crate) fn harness_qualified_submission(input: &str, harness: &str) -> Option<String> {
    slash_commands::harness_qualified_command(input, harness)
}
