use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::capabilities::{SessionConfigChoice, SessionConfigOption, SessionConfigOptionKind};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalPolicy {
    #[default]
    Manual,
    AllowEdits,
    Auto,
    Bypass,
}

impl ApprovalPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AllowEdits => "allow_edits",
            Self::Auto => "auto",
            Self::Bypass => "bypass",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::AllowEdits => "Allow Edits",
            Self::Auto => "Auto",
            Self::Bypass => "Bypass / Yolo",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match normalize_mode_id(value).as_str() {
            "manual" | "default" | "ask" | "prompt" | "always_ask" => Some(Self::Manual),
            "allow_edits" | "acceptedits" | "accept_edits" | "auto_edit" | "edits" | "write" => {
                Some(Self::AllowEdits)
            }
            "auto" | "automode" | "auto_mode" | "more_auto" => Some(Self::Auto),
            "bypass" | "yolo" | "bypasspermissions" | "bypass_permissions" | "full_access"
            | "fullaccess" | "dontask" | "dont_ask" | "never_ask" | "autoaccept" | "sysadmin" => {
                Some(Self::Bypass)
            }
            _ => None,
        }
    }
}

pub fn classify_mode_id(mode_id: &str) -> ApprovalPolicy {
    ApprovalPolicy::parse(mode_id).unwrap_or(ApprovalPolicy::Manual)
}

pub fn mode_choice_policy(choice: &SessionConfigChoice) -> Option<ApprovalPolicy> {
    ApprovalPolicy::parse(&choice.value).or_else(|| ApprovalPolicy::parse(&choice.name))
}

pub fn client_mode_choices() -> Vec<SessionConfigChoice> {
    vec![
        SessionConfigChoice {
            value: "manual".to_owned(),
            name: "Manual".to_owned(),
            description: Some("Prompt before tool actions".to_owned()),
            group: None,
        },
        SessionConfigChoice {
            value: "allow_edits".to_owned(),
            name: "Allow Edits".to_owned(),
            description: Some("Auto-approve workspace file edits; prompt on commands".to_owned()),
            group: None,
        },
        SessionConfigChoice {
            value: "auto".to_owned(),
            name: "Auto".to_owned(),
            description: Some(
                "Delegate ordinary decisions to native Auto when available".to_owned(),
            ),
            group: None,
        },
        SessionConfigChoice {
            value: "bypass".to_owned(),
            name: "Bypass / Yolo".to_owned(),
            description: Some("Auto-approve all permission requests without prompting".to_owned()),
            group: None,
        },
    ]
}

pub fn match_native_mode(policy: ApprovalPolicy, choices: &[SessionConfigChoice]) -> Option<&str> {
    choices
        .iter()
        .find(|choice| {
            let classified = mode_choice_policy(choice);
            if policy == ApprovalPolicy::Manual {
                classified == Some(ApprovalPolicy::Manual)
                    && !non_approval_native_mode(&choice.value)
            } else {
                classified == Some(policy)
            }
        })
        .map(|choice| choice.value.as_str())
}

pub fn match_execution_mode(
    policy: ApprovalPolicy,
    choices: &[SessionConfigChoice],
) -> Option<&str> {
    match_native_mode(policy, choices).or_else(|| {
        if policy == ApprovalPolicy::Auto {
            None
        } else {
            choices
                .iter()
                .find(|choice| {
                    mode_choice_policy(choice) == Some(ApprovalPolicy::Manual)
                        && !non_approval_native_mode(&choice.value)
                })
                .map(|choice| choice.value.as_str())
        }
    })
}

pub fn non_approval_native_mode(mode_id: &str) -> bool {
    matches!(
        normalize_mode_id(mode_id).as_str(),
        "plan" | "read_only" | "readonly"
    )
}

fn normalize_mode_id(value: &str) -> String {
    value
        .trim()
        .chars()
        .map(|ch| {
            if ch == '-' || ch == ' ' {
                '_'
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect()
}

pub fn match_requested_mode<'a>(
    requested: &str,
    choices: &'a [SessionConfigChoice],
) -> Option<&'a str> {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(exact) = choices.iter().find(|choice| {
        choice.value.eq_ignore_ascii_case(trimmed) || choice.name.eq_ignore_ascii_case(trimmed)
    }) {
        return Some(exact.value.as_str());
    }
    let policy = ApprovalPolicy::parse(trimmed)?;
    match_native_mode(policy, choices)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeSelection {
    pub native_mode: String,
    pub mode_in_effect: String,
}

impl ModeSelection {
    fn native(mode_id: &str) -> Self {
        Self {
            native_mode: mode_id.to_owned(),
            mode_in_effect: mode_id.to_owned(),
        }
    }

    fn client_policy(policy: ApprovalPolicy, native_mode: &str) -> Self {
        Self {
            native_mode: native_mode.to_owned(),
            mode_in_effect: policy.as_str().to_owned(),
        }
    }
}

pub fn select_mode(
    requested: &str,
    current: Option<&str>,
    choices: &[SessionConfigChoice],
) -> Option<ModeSelection> {
    let requested = requested.trim();
    if let Some(exact) = choices
        .iter()
        .find(|choice| choice.value.eq_ignore_ascii_case(requested))
    {
        return Some(ModeSelection::native(&exact.value));
    }
    let Some(requested_policy) = ApprovalPolicy::parse(requested) else {
        return match_requested_mode(requested, choices).map(ModeSelection::native);
    };
    let policy = if requested_policy == ApprovalPolicy::Auto
        && match_native_mode(ApprovalPolicy::Auto, choices).is_none()
    {
        ApprovalPolicy::Manual
    } else {
        requested_policy
    };
    match_native_mode(policy, choices)
        .map(ModeSelection::native)
        .or_else(|| {
            match_execution_mode(policy, choices)
                .map(|native_mode| ModeSelection::client_policy(policy, native_mode))
        })
        .or_else(|| {
            closest_mode(policy, current, choices).map(|(choice, fit)| {
                if fit.leaves_decisions_to_client() {
                    ModeSelection::client_policy(policy, &choice.value)
                } else {
                    ModeSelection::native(&choice.value)
                }
            })
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ModeFit {
    WithinPolicy,
    ReadOnly,
    HarnessDefined,
    Looser(ApprovalPolicy),
    Planning,
}

impl ModeFit {
    fn of(policy: ApprovalPolicy, choice: &SessionConfigChoice) -> Self {
        if normalize_mode_id(&choice.value) == "plan" {
            return Self::Planning;
        }
        if non_approval_native_mode(&choice.value) {
            return Self::ReadOnly;
        }
        match mode_choice_policy(choice) {
            Some(native) if native <= policy => Self::WithinPolicy,
            Some(native) => Self::Looser(native),
            None => Self::HarnessDefined,
        }
    }

    fn leaves_decisions_to_client(self) -> bool {
        matches!(
            self,
            Self::WithinPolicy | Self::ReadOnly | Self::HarnessDefined
        )
    }
}

fn closest_mode<'a>(
    policy: ApprovalPolicy,
    current: Option<&str>,
    choices: &'a [SessionConfigChoice],
) -> Option<(&'a SessionConfigChoice, ModeFit)> {
    let rated = || {
        choices
            .iter()
            .map(|choice| (choice, ModeFit::of(policy, choice)))
    };
    let active = rated().find(|(choice, _)| Some(choice.value.as_str()) == current);
    active
        .filter(|(_, fit)| fit.leaves_decisions_to_client())
        .or_else(|| {
            rated()
                .filter(|(_, fit)| fit.leaves_decisions_to_client())
                .min_by_key(|(_, fit)| *fit)
        })
        .or_else(|| active.filter(|(_, fit)| *fit == ModeFit::Planning))
        .or_else(|| rated().min_by_key(|(_, fit)| *fit))
}

pub fn parse_v1_modes_option(modes: &Value) -> Option<SessionConfigOption> {
    let list = modes.get("availableModes").and_then(Value::as_array)?;
    let mut choices = Vec::new();
    for item in list {
        let Some(value) = item
            .get("id")
            .or_else(|| item.get("modeId"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or(value);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        choices.push(SessionConfigChoice {
            value: value.to_owned(),
            name: name.to_owned(),
            description,
            group: None,
        });
    }
    if choices.is_empty() {
        return None;
    }
    let current_value = modes
        .get("currentModeId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || {
                choices
                    .first()
                    .map_or_else(String::new, |choice| choice.value.clone())
            },
            str::to_owned,
        );
    Some(SessionConfigOption {
        id: "mode".to_owned(),
        name: "Mode".to_owned(),
        description: None,
        category: Some("mode".to_owned()),
        kind: SessionConfigOptionKind::Select {
            current_value,
            options: choices,
        },
    })
}
