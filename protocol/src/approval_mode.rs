use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::capabilities::{SessionConfigChoice, SessionConfigOption, SessionConfigOptionKind};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        match value.trim().to_ascii_lowercase().as_str() {
            "manual" | "default" | "ask" | "prompt" | "always_ask" | "always-ask" => {
                Some(Self::Manual)
            }
            "allow_edits" | "allow-edits" | "acceptedits" | "accept_edits" | "accept-edits"
            | "auto_edit" | "auto-edit" | "edits" | "write" => Some(Self::AllowEdits),
            "auto" | "more_auto" | "more-auto" => Some(Self::Auto),
            "bypass" | "yolo" | "bypasspermissions" | "bypass_permissions"
            | "bypass-permissions" | "full-access" | "full_access" | "fullaccess" | "dontask"
            | "dont_ask" | "dont-ask" | "never_ask" | "never-ask" | "autoaccept" | "sysadmin" => {
                Some(Self::Bypass)
            }
            _ => None,
        }
    }
}

pub fn classify_mode_id(mode_id: &str) -> ApprovalPolicy {
    ApprovalPolicy::parse(mode_id).unwrap_or(ApprovalPolicy::Manual)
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
            value: "bypass".to_owned(),
            name: "Bypass / Yolo".to_owned(),
            description: Some("Auto-approve all permission requests without prompting".to_owned()),
            group: None,
        },
    ]
}

pub fn match_native_mode(policy: ApprovalPolicy, choices: &[SessionConfigChoice]) -> Option<&str> {
    let find_by_policy = |target: ApprovalPolicy| {
        choices
            .iter()
            .find(|choice| {
                let classified = classify_mode_id(&choice.value);
                if target == ApprovalPolicy::Manual {
                    let lower = choice.value.to_ascii_lowercase();
                    classified == ApprovalPolicy::Manual
                        && !matches!(lower.as_str(), "plan" | "read-only" | "read_only")
                } else {
                    classified == target
                }
            })
            .map(|choice| choice.value.as_str())
    };
    match policy {
        ApprovalPolicy::Bypass => find_by_policy(ApprovalPolicy::Bypass)
            .or_else(|| find_by_policy(ApprovalPolicy::Auto))
            .or_else(|| find_by_policy(ApprovalPolicy::AllowEdits)),
        ApprovalPolicy::Auto => find_by_policy(ApprovalPolicy::Auto)
            .or_else(|| find_by_policy(ApprovalPolicy::AllowEdits))
            .or_else(|| find_by_policy(ApprovalPolicy::Bypass)),
        ApprovalPolicy::AllowEdits => find_by_policy(ApprovalPolicy::AllowEdits)
            .or_else(|| find_by_policy(ApprovalPolicy::Auto)),
        ApprovalPolicy::Manual => find_by_policy(ApprovalPolicy::Manual).or_else(|| {
            choices
                .iter()
                .find(|choice| classify_mode_id(&choice.value) == ApprovalPolicy::Manual)
                .map(|choice| choice.value.as_str())
        }),
    }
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
        .map(str::to_owned)
        .unwrap_or_else(|| choices[0].value.clone());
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
