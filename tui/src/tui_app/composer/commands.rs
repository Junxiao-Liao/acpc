use acpc_core::orchestration::SWARM_COMMAND;
use acpc_core::research::RESEARCH_COMMAND;
use acpc_core::slash_commands::{
    self, SlashCommandMatch as UnifiedSlashMatch, SlashCommandSource, SlashCommandSpec,
};
use acpc_protocol::capabilities::SessionControls;
use rust_i18n::t;

use crate::strings::commands;
use crate::tui_app::theme::active_theme;

pub(crate) const SIDE_QUESTION_COMMAND: &str = "/btw";
pub(crate) const PROFILE_COMMAND: &str = "/profile";

#[derive(Clone, Copy)]
pub(crate) struct SlashCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description_key: &'static str,
    pub completes_on_enter: bool,
    pub accepts_args: bool,
    pub input_hint_key: Option<&'static str>,
    pub choices: &'static [(&'static str, Option<&'static str>)],
}

#[derive(Clone)]
pub(crate) struct SlashMatch {
    pub unified: UnifiedSlashMatch,
    pub command: Option<&'static SlashCommand>,
    pub is_current: bool,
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

const THEME_CHOICES: &[(&str, Option<&str>)] = &[
    ("auto", Some(commands::THEME_AUTO)),
    ("light", None),
    ("dark", None),
    ("16-color", None),
    ("high-contrast", None),
];

const COPY_CHOICES: &[(&str, Option<&str>)] = &[
    ("last", Some(commands::COPY_LAST)),
    ("code", Some(commands::COPY_CODE)),
    ("all", Some(commands::COPY_ALL)),
];

pub(crate) const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "/connect",
        aliases: &["/harnesses", "/login"],
        description_key: commands::DESCRIPTION_CONNECT,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/tiers",
        aliases: &["/tier", "/fusion", "/model", "/effort"],
        description_key: commands::DESCRIPTION_TIERS,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/mode",
        aliases: &[],
        description_key: commands::DESCRIPTION_MODE,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: RESEARCH_COMMAND,
        aliases: &[],
        description_key: commands::DESCRIPTION_RESEARCH,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: Some(commands::HINT_RESEARCH),
        choices: &[],
    },
    SlashCommand {
        name: SWARM_COMMAND,
        aliases: &[],
        description_key: commands::DESCRIPTION_SWARM,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: Some(commands::HINT_SWARM),
        choices: &[],
    },
    SlashCommand {
        name: SIDE_QUESTION_COMMAND,
        aliases: &[],
        description_key: commands::DESCRIPTION_SIDE_QUESTION,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: Some(commands::HINT_SIDE_QUESTION),
        choices: &[],
    },
    SlashCommand {
        name: "/theme",
        aliases: &[],
        description_key: commands::DESCRIPTION_THEME,
        completes_on_enter: true,
        accepts_args: true,
        input_hint_key: None,
        choices: THEME_CHOICES,
    },
    SlashCommand {
        name: "/resume",
        aliases: &["/sessions"],
        description_key: commands::DESCRIPTION_RESUME,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/new",
        aliases: &["/clear"],
        description_key: commands::DESCRIPTION_NEW,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/remote-control",
        aliases: &["/rc", "/bridge"],
        description_key: commands::DESCRIPTION_REMOTE_CONTROL,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/copy",
        aliases: &[],
        description_key: commands::DESCRIPTION_COPY,
        completes_on_enter: false,
        accepts_args: true,
        input_hint_key: None,
        choices: COPY_CHOICES,
    },
    SlashCommand {
        name: "/fork",
        aliases: &[],
        description_key: commands::DESCRIPTION_FORK,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/export",
        aliases: &[],
        description_key: commands::DESCRIPTION_EXPORT,
        completes_on_enter: false,
        accepts_args: true,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/tree",
        aliases: &["/rewind"],
        description_key: commands::DESCRIPTION_TREE,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: PROFILE_COMMAND,
        aliases: &[],
        description_key: commands::DESCRIPTION_PROFILE,
        completes_on_enter: false,
        accepts_args: true,
        input_hint_key: None,
        choices: &[],
    },
    SlashCommand {
        name: "/help",
        aliases: &[],
        description_key: commands::DESCRIPTION_HELP,
        completes_on_enter: false,
        accepts_args: false,
        input_hint_key: None,
        choices: &[],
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
            SlashMatch {
                unified,
                command,
                is_current: false,
            }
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
    let choices = command_choices(input);
    if choices.is_empty() {
        match_slash_commands(input, controls, harness)
    } else {
        choices
    }
}

fn command_choices(input: &str) -> Vec<SlashMatch> {
    let Some((token, typed)) = input.split_once(' ') else {
        return Vec::new();
    };
    let typed = typed.trim().to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .enumerate()
        .filter(|(_, command)| command.name.eq_ignore_ascii_case(token))
        .flat_map(|(index, command)| {
            command
                .choices
                .iter()
                .map(move |choice| (index, command.name, choice))
        })
        .filter(|(_, _, (choice, _))| choice.starts_with(&typed))
        .map(|(index, name, (choice, description_key))| {
            let line = format!("{name} {choice}");
            SlashMatch {
                unified: UnifiedSlashMatch {
                    source: SlashCommandSource::BuiltIn { index },
                    name: line.clone(),
                    display_token: line.clone(),
                    dispatch_text: line,
                    matched_alias: None,
                    aliases: Vec::new(),
                    description: description_key.map(|key| t!(key).into_owned()),
                    input_hint: None,
                },
                command: None,
                is_current: name == "/theme" && *choice == active_theme().as_str(),
            }
        })
        .collect()
}

pub(crate) fn is_unknown_command(line: &str, controls: &SessionControls) -> bool {
    let token = line.split_whitespace().next().unwrap_or_default();
    harness_lacks_command(line, controls) && resolve_slash_command(token).is_none()
}

pub(crate) fn harness_lacks_command(line: &str, controls: &SessionControls) -> bool {
    let token = line.split_whitespace().next().unwrap_or_default();
    let Some(name) = token.strip_prefix('/') else {
        return false;
    };
    let looks_like_a_command = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && !name.contains(['/', '.']);
    let offered = controls.commands.iter().any(|command| {
        command
            .name
            .trim_start_matches('/')
            .eq_ignore_ascii_case(name)
    });
    looks_like_a_command && !offered
}

pub(crate) fn harness_qualified_submission(input: &str, harness: &str) -> Option<String> {
    slash_commands::harness_qualified_command(input, harness)
}
