use std::collections::BTreeMap;

use acpc_core::{Harness, RegistryAgentCandidate, RegistryResolution};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};

use rust_i18n::t;

use crate::strings::connect;
use crate::tui_app::command_line::{
    derive_id_from_command, format_cmd_line, non_empty, split_tokens,
};
use crate::tui_app::text_input::TextInput;

#[derive(Clone)]
pub(crate) struct HarnessForm {
    pub original_id: Option<String>,
    pub command_line: TextInput,
    pub default_model: TextInput,
    pub id_override: TextInput,
    pub id_touched: bool,
    pub env: TextInput,
    pub login: TextInput,
    pub consumer_subscription: bool,
    pub show_advanced: bool,
    pub focused: usize,
    pub error: String,
    pub probe_status: Option<Result<String, String>>,
    pub probed_models: Vec<SessionModel>,
    pub probed_effort_options: Vec<SessionConfigChoice>,
    pub probed_current_effort: Option<String>,
    pub probed_effort_model: Option<String>,
    pub default_effort: Option<String>,
    pub hint: String,
}

impl HarnessForm {
    pub(crate) fn empty() -> Self {
        Self {
            original_id: None,
            command_line: TextInput::default(),
            default_model: TextInput::default(),
            id_override: TextInput::default(),
            id_touched: false,
            env: TextInput::default(),
            login: TextInput::default(),
            consumer_subscription: false,
            show_advanced: false,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: Vec::new(),
            probed_effort_options: Vec::new(),
            probed_current_effort: None,
            probed_effort_model: None,
            default_effort: None,
            hint: String::new(),
        }
    }

    pub(crate) fn prefill_from_registry(agent: &RegistryAgentCandidate) -> Self {
        let cmd_line = match &agent.resolution {
            RegistryResolution::LocalBinary { command, args } => format_cmd_line(command, args),
            RegistryResolution::PackageRunner { command, args, .. } => {
                format_cmd_line(command, args)
            }
            RegistryResolution::Unavailable {
                expected_binary,
                suggested_args,
            } => format_cmd_line(expected_binary.as_deref().unwrap_or(""), suggested_args),
        };
        let hint = agent
            .website
            .as_deref()
            .or(agent.repository.as_deref())
            .map_or_default(|url| t!(connect::FORM_INSTALL_INFO, url = url).into_owned());
        Self {
            original_id: None,
            command_line: TextInput::new(cmd_line),
            default_model: TextInput::default(),
            id_override: TextInput::new(agent.id.clone()),
            id_touched: true,
            env: TextInput::default(),
            login: TextInput::default(),
            consumer_subscription: false,
            show_advanced: false,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: Vec::new(),
            probed_effort_options: Vec::new(),
            probed_current_effort: None,
            probed_effort_model: None,
            default_effort: None,
            hint,
        }
    }

    pub(crate) fn from_existing(
        id: &str,
        harness: &Harness,
        cached_models: Vec<SessionModel>,
        default_effort: Option<String>,
    ) -> Self {
        let env = harness
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        let login = harness
            .login
            .as_ref()
            .map_or_default(|cfg| format_cmd_line(&cfg.command, &cfg.args));
        let has_advanced = !env.is_empty() || harness.consumer_subscription;
        Self {
            original_id: Some(id.to_owned()),
            command_line: TextInput::new(format_cmd_line(&harness.command, &harness.args)),
            default_model: TextInput::new(harness.default_model.clone().unwrap_or_default()),
            id_override: TextInput::new(id.to_owned()),
            id_touched: true,
            env: TextInput::new(env),
            login: TextInput::new(login),
            consumer_subscription: harness.consumer_subscription,
            show_advanced: has_advanced,
            focused: 0,
            error: String::new(),
            probe_status: None,
            probed_models: cached_models,
            probed_effort_options: Vec::new(),
            probed_current_effort: None,
            probed_effort_model: None,
            default_effort,
            hint: String::new(),
        }
    }

    pub(crate) fn derived_id(&self) -> String {
        if self.id_touched && !self.id_override.value().trim().is_empty() {
            return self.id_override.value().trim().to_owned();
        }
        derive_id_from_command(self.command_line.value())
    }

    pub(crate) fn focus_slots(&self) -> Vec<HarnessFormSlot> {
        let mut slots = vec![
            HarnessFormSlot::CommandLine,
            HarnessFormSlot::DefaultModel,
            HarnessFormSlot::Login,
            HarnessFormSlot::ToggleAdvanced,
        ];
        if self.show_advanced {
            slots.push(HarnessFormSlot::IdOverride);
            slots.push(HarnessFormSlot::Env);
            slots.push(HarnessFormSlot::ConsumerSub);
        }
        slots.push(HarnessFormSlot::Probe);
        slots.push(HarnessFormSlot::Save);
        slots.push(HarnessFormSlot::Cancel);
        slots
    }

    pub(crate) fn focused_slot(&self) -> HarnessFormSlot {
        let slots = self.focus_slots();
        slots
            .get(self.focused)
            .or(slots.last())
            .copied()
            .unwrap_or(HarnessFormSlot::CommandLine)
    }

    pub(crate) fn to_harness(&self) -> Result<(String, Harness), String> {
        let tokens = split_tokens(self.command_line.value());
        let Some((command, args)) = tokens.split_first() else {
            return Err(t!(connect::FORM_COMMAND_REQUIRED).into_owned());
        };
        let id = self.derived_id();
        if id.is_empty() {
            return Err(t!(connect::FORM_ID_UNDERIVABLE).into_owned());
        }
        let mut env = BTreeMap::new();
        for pair in self
            .env
            .value()
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let Some((k, v)) = pair.split_once('=') else {
                return Err(t!(connect::FORM_INVALID_ENV, entry = pair).into_owned());
            };
            env.insert(k.trim().to_owned(), v.trim().to_owned());
        }
        let login_tokens = split_tokens(self.login.value());
        let login = login_tokens.split_first().map(|(command, args)| {
            acpc_protocol::capabilities::HarnessLoginConfig {
                command: command.clone(),
                args: args.to_vec(),
            }
        });
        let default_model = non_empty(self.default_model.value());
        Ok((
            id,
            Harness {
                command: command.clone(),
                args: args.to_vec(),
                env,
                login,
                consumer_subscription: self.consumer_subscription,
                default_model,
            },
        ))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HarnessFormSlot {
    CommandLine,
    DefaultModel,
    ToggleAdvanced,
    IdOverride,
    Env,
    Login,
    ConsumerSub,
    Probe,
    Save,
    Cancel,
}

#[derive(Clone)]
pub(crate) struct RunnerConsent {
    pub id: String,
    pub name: String,
    pub package: Option<RunnerPackage>,
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct RunnerPackage {
    pub runner: String,
    pub name: String,
    pub runner_available: bool,
}
