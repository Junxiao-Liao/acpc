use std::collections::BTreeMap;

use acpc_core::{Harness, RegistryAgentCandidate, RegistryResolution};
use acpc_protocol::capabilities::{HarnessLoginConfig, SessionConfigChoice, SessionModel};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::command_line::{
    derive_id_from_command, format_cmd_line, format_environment, non_empty, split_environment,
    split_tokens,
};
use crate::tui_app::text_input::TextInput;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HarnessFormRow {
    Command,
    Name,
    DefaultModel,
    Login,
    Environment,
    Account,
    LoadModels,
    Submit,
}

impl HarnessFormRow {
    pub(crate) const EDIT_ROWS: [Self; 7] = [
        Self::Command,
        Self::Name,
        Self::DefaultModel,
        Self::Login,
        Self::Environment,
        Self::Account,
        Self::LoadModels,
    ];

    pub(crate) const ADD_ROWS: [Self; 8] = [
        Self::Command,
        Self::Name,
        Self::DefaultModel,
        Self::Login,
        Self::Environment,
        Self::Account,
        Self::LoadModels,
        Self::Submit,
    ];
}

#[derive(Clone, Default)]
pub(crate) struct HarnessFormFields {
    pub command_line: TextInput,
    pub name: TextInput,
    pub default_model: TextInput,
    pub login: TextInput,
    pub env: TextInput,
    pub consumer_subscription: bool,
    pub default_effort: Option<String>,
}

#[derive(Clone)]
pub(crate) struct SavedHarness {
    pub id: String,
    pub harness: Harness,
    pub fields: HarnessFormFields,
}

#[derive(Clone)]
pub(crate) struct HarnessForm {
    pub saved: Option<SavedHarness>,
    pub fields: HarnessFormFields,
    pub focused: HarnessFormRow,
    pub status: Option<Result<String, String>>,
    pub refused: bool,
    pub install_page: Option<String>,
    pub probed_models: Vec<SessionModel>,
    pub probed_effort_options: Vec<SessionConfigChoice>,
    pub probed_current_effort: Option<String>,
    pub probed_effort_model: Option<String>,
}

impl HarnessForm {
    pub(crate) fn empty() -> Self {
        Self::with_fields(HarnessFormFields::default())
    }

    fn with_fields(fields: HarnessFormFields) -> Self {
        Self {
            saved: None,
            fields,
            focused: HarnessFormRow::Command,
            status: None,
            refused: false,
            install_page: None,
            probed_models: Vec::new(),
            probed_effort_options: Vec::new(),
            probed_current_effort: None,
            probed_effort_model: None,
        }
    }

    pub(crate) fn prefill_from_registry(agent: &RegistryAgentCandidate) -> Self {
        let (command, args) = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args }
            | RegistryResolution::PackageRunner { command, args, .. } => (command.as_str(), args),
            RegistryResolution::Unavailable {
                expected_binary,
                suggested_args,
            } => (
                expected_binary.as_deref().unwrap_or_default(),
                suggested_args,
            ),
        };
        Self {
            install_page: agent.website.clone().or_else(|| agent.repository.clone()),
            ..Self::with_fields(HarnessFormFields {
                command_line: TextInput::new(format_cmd_line(command, args)),
                name: TextInput::new(agent.id.clone()),
                ..HarnessFormFields::default()
            })
        }
    }

    pub(crate) fn from_existing(
        id: &str,
        harness: &Harness,
        cached_models: Vec<SessionModel>,
        default_effort: Option<String>,
    ) -> Self {
        let login = harness
            .login
            .as_ref()
            .map_or_default(|login| format_cmd_line(&login.command, &login.args));
        let fields = HarnessFormFields {
            command_line: TextInput::new(format_cmd_line(&harness.command, &harness.args)),
            name: TextInput::new(id.to_owned()),
            default_model: TextInput::new(harness.default_model.clone().unwrap_or_default()),
            login: TextInput::new(login),
            env: TextInput::new(format_environment(&harness.env)),
            consumer_subscription: harness.consumer_subscription,
            default_effort,
        };
        Self {
            saved: Some(SavedHarness {
                id: id.to_owned(),
                harness: harness.clone(),
                fields: fields.clone(),
            }),
            probed_models: cached_models,
            ..Self::with_fields(fields)
        }
    }

    pub(crate) fn has_edits(&self) -> bool {
        self.saved
            .as_ref()
            .is_none_or(|saved| !saved.fields.same_values(&self.fields))
    }

    pub(crate) fn starts_another_command(&self, harness: &Harness) -> bool {
        self.saved.as_ref().is_none_or(|saved| {
            saved.harness.command != harness.command || saved.harness.args != harness.args
        })
    }

    pub(crate) fn derived_id(&self) -> String {
        non_empty(self.fields.name.value())
            .unwrap_or_else(|| derive_id_from_command(self.fields.command_line.value()))
    }

    pub(crate) fn rows(&self) -> &'static [HarnessFormRow] {
        if self.saved.is_none() {
            &HarnessFormRow::ADD_ROWS
        } else {
            &HarnessFormRow::EDIT_ROWS
        }
    }

    pub(crate) fn step_row(&self, delta: isize) -> HarnessFormRow {
        let rows = self.rows();
        let count = rows.len() as isize;
        let index = rows
            .iter()
            .position(|row| *row == self.focused)
            .unwrap_or(0) as isize;
        let next = (index + delta).rem_euclid(count) as usize;
        rows.get(next).copied().unwrap_or(self.focused)
    }

    pub(crate) fn text_input(&self, row: HarnessFormRow) -> Option<&TextInput> {
        let fields = &self.fields;
        match row {
            HarnessFormRow::Command => Some(&fields.command_line),
            HarnessFormRow::Name => Some(&fields.name),
            HarnessFormRow::DefaultModel => Some(&fields.default_model),
            HarnessFormRow::Login => Some(&fields.login),
            HarnessFormRow::Environment => Some(&fields.env),
            HarnessFormRow::Account | HarnessFormRow::LoadModels | HarnessFormRow::Submit => None,
        }
    }

    pub(crate) fn text_input_mut(&mut self, row: HarnessFormRow) -> Option<&mut TextInput> {
        let fields = &mut self.fields;
        match row {
            HarnessFormRow::Command => Some(&mut fields.command_line),
            HarnessFormRow::Name => Some(&mut fields.name),
            HarnessFormRow::DefaultModel => Some(&mut fields.default_model),
            HarnessFormRow::Login => Some(&mut fields.login),
            HarnessFormRow::Environment => Some(&mut fields.env),
            HarnessFormRow::Account | HarnessFormRow::LoadModels | HarnessFormRow::Submit => None,
        }
    }

    pub(crate) fn to_harness(&self) -> Result<(String, Harness), String> {
        let fields = &self.fields;
        let tokens = split_tokens(fields.command_line.value());
        let Some((command, args)) = tokens.split_first() else {
            return Err(t!(connect::FORM_COMMAND_REQUIRED).into_owned());
        };
        let id = self.derived_id();
        if id.is_empty() {
            return Err(t!(connect::FORM_ID_UNDERIVABLE).into_owned());
        }
        let mut env = BTreeMap::new();
        for entry in split_environment(fields.env.value()) {
            let Some((name, value)) = entry.split_once('=') else {
                return Err(t!(connect::FORM_INVALID_ENV, entry = entry).into_owned());
            };
            env.insert(name.trim().to_owned(), value.to_owned());
        }
        let login = split_tokens(fields.login.value())
            .split_first()
            .map(|(command, args)| HarnessLoginConfig {
                command: command.clone(),
                args: args.to_vec(),
            });
        Ok((
            id,
            Harness {
                command: command.clone(),
                args: args.to_vec(),
                env,
                login,
                consumer_subscription: fields.consumer_subscription,
                default_model: non_empty(fields.default_model.value()),
            },
        ))
    }
}

impl HarnessFormFields {
    fn same_values(&self, other: &Self) -> bool {
        self.command_line.value() == other.command_line.value()
            && self.name.value() == other.name.value()
            && self.default_model.value() == other.default_model.value()
            && self.login.value() == other.login.value()
            && self.env.value() == other.env.value()
            && self.consumer_subscription == other.consumer_subscription
            && self.default_effort == other.default_effort
    }
}

#[derive(Clone)]
pub(crate) struct RunnerConsent {
    pub id: String,
    pub name: String,
    pub runner: String,
    pub package: String,
    pub runner_available: bool,
    pub command: String,
    pub args: Vec<String>,
}
