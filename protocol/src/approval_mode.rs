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

    const FROM_STRICT_TO_LOOSE: [Self; 4] =
        [Self::Manual, Self::AllowEdits, Self::Auto, Self::Bypass];

    pub fn parse(value: &str) -> Option<Self> {
        let word = normalize_mode_id(value);
        Self::FROM_STRICT_TO_LOOSE
            .into_iter()
            .find(|policy| policy.words().contains(&word.as_str()))
    }

    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Manual => &[
                "manual",
                "default",
                "approve",
                "always_ask",
                "ask_before_edits",
                "prompt",
                "ask",
            ],
            Self::AllowEdits => &[
                "allow_edits",
                "accept_edits",
                "acceptedits",
                "auto_edit",
                "autoedit",
                "edits",
                "write",
            ],
            Self::Auto => &[
                "smart",
                "smart_approve",
                "more_auto",
                "auto_mode",
                "automode",
                "auto",
            ],
            Self::Bypass => &[
                "bypass",
                "bypass_permissions",
                "bypasspermissions",
                "yolo",
                "full_access",
                "fullaccess",
                "never_ask",
                "auto_approve",
                "autoaccept",
                "sysadmin",
            ],
        }
    }

    fn word_rank(self, word: &str) -> usize {
        self.words()
            .iter()
            .position(|known| *known == word)
            .unwrap_or(usize::MAX)
    }
}

const WORDS_ONLY_CHOSEN_BY_NAME: &[&str] = &[
    "plan",
    "ask",
    "chat",
    "architect",
    "spec",
    "autopilot",
    "dont_ask",
    "dontask",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModeMeaning {
    Approval(ApprovalPolicy),
    ReadOnly,
    OnlyChosenByName,
    HarnessDefined,
}

impl ModeMeaning {
    fn of(choice: &SessionConfigChoice) -> Self {
        Self::of_word(&normalize_mode_id(&choice.value))
            .or_else(|| Self::of_word(&normalize_mode_id(&choice.name)))
            .unwrap_or(Self::HarnessDefined)
    }

    fn of_word(word: &str) -> Option<Self> {
        if WORDS_ONLY_CHOSEN_BY_NAME.contains(&word) {
            return Some(Self::OnlyChosenByName);
        }
        if matches!(word, "read_only" | "readonly") {
            return Some(Self::ReadOnly);
        }
        ApprovalPolicy::parse(word).map(Self::Approval)
    }
}

pub fn classify_mode_id(mode_id: &str) -> ApprovalPolicy {
    ApprovalPolicy::parse(mode_id).unwrap_or(ApprovalPolicy::Manual)
}

pub fn mode_choice_policy(choice: &SessionConfigChoice) -> ApprovalPolicy {
    match ModeMeaning::of(choice) {
        ModeMeaning::Approval(policy) => policy,
        ModeMeaning::ReadOnly | ModeMeaning::OnlyChosenByName | ModeMeaning::HarnessDefined => {
            ApprovalPolicy::Manual
        }
    }
}

pub fn client_mode_choices() -> Vec<SessionConfigChoice> {
    vec![
        SessionConfigChoice {
            value: "manual".to_owned(),
            name: "Manual".to_owned(),
            description: Some("Ask before every action".to_owned()),
            group: None,
        },
        SessionConfigChoice {
            value: "allow_edits".to_owned(),
            name: "Allow Edits".to_owned(),
            description: Some("Edit files without asking, ask before commands".to_owned()),
            group: None,
        },
        SessionConfigChoice {
            value: "auto".to_owned(),
            name: "Auto".to_owned(),
            description: Some("The harness decides what needs a question".to_owned()),
            group: None,
        },
        SessionConfigChoice {
            value: "bypass".to_owned(),
            name: "Bypass / Yolo".to_owned(),
            description: Some("Never ask".to_owned()),
            group: None,
        },
    ]
}

pub fn client_only_modes() -> Vec<SessionConfigChoice> {
    client_mode_choices()
        .into_iter()
        .filter(|choice| classify_mode_id(&choice.value) != ApprovalPolicy::Auto)
        .collect()
}

pub fn offered_modes(
    current: Option<&str>,
    native: &[SessionConfigChoice],
) -> Vec<SessionConfigChoice> {
    let approval_modes = client_mode_choices()
        .into_iter()
        .filter_map(|client| offered_for_policy(client, current, native))
        .collect::<Vec<_>>();
    let others = native
        .iter()
        .filter(|choice| {
            !approval_modes
                .iter()
                .any(|offered| offered.value.eq_ignore_ascii_case(&choice.value))
        })
        .cloned()
        .collect::<Vec<_>>();
    [approval_modes, others].concat()
}

fn offered_for_policy(
    client: SessionConfigChoice,
    current: Option<&str>,
    native: &[SessionConfigChoice],
) -> Option<SessionConfigChoice> {
    let policy = classify_mode_id(&client.value);
    match native_choice(policy, native) {
        Some(choice) => Some(choice.clone()),
        None => select_policy(policy, current, native)
            .is_some_and(|selected| selected.mode_in_effect == client.value)
            .then_some(client),
    }
}

pub fn match_native_mode(policy: ApprovalPolicy, choices: &[SessionConfigChoice]) -> Option<&str> {
    native_choice(policy, choices).map(|choice| choice.value.as_str())
}

fn native_choice(
    policy: ApprovalPolicy,
    choices: &[SessionConfigChoice],
) -> Option<&SessionConfigChoice> {
    choices
        .iter()
        .filter(|choice| ModeMeaning::of(choice) == ModeMeaning::Approval(policy))
        .min_by_key(|choice| policy.word_rank(&normalize_mode_id(&choice.value)))
}

fn normalize_mode_id(value: &str) -> String {
    value
        .rsplit_once('#')
        .map_or(value, |(_, fragment)| fragment)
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
    pub chosen_policy: ApprovalPolicy,
}

impl ModeSelection {
    fn native(choice: &SessionConfigChoice, chosen_policy: ApprovalPolicy) -> Self {
        Self {
            native_mode: choice.value.clone(),
            mode_in_effect: choice.value.clone(),
            chosen_policy,
        }
    }

    fn client_policy(policy: ApprovalPolicy, choice: &SessionConfigChoice) -> Self {
        Self {
            native_mode: choice.value.clone(),
            mode_in_effect: policy.as_str().to_owned(),
            chosen_policy: policy,
        }
    }
}

pub fn select_mode(
    requested: &str,
    current: Option<&str>,
    choices: &[SessionConfigChoice],
) -> Option<ModeSelection> {
    let requested = requested.trim();
    let named = |name: &str| name.eq_ignore_ascii_case(requested);
    if let Some(choice) = choices.iter().find(|choice| named(&choice.value)) {
        return Some(ModeSelection::native(choice, mode_choice_policy(choice)));
    }
    match ApprovalPolicy::parse(requested) {
        Some(policy) => select_policy(policy, current, choices),
        None => choices
            .iter()
            .find(|choice| named(&choice.name))
            .map(|choice| ModeSelection::native(choice, mode_choice_policy(choice))),
    }
}

fn select_policy(
    requested: ApprovalPolicy,
    current: Option<&str>,
    choices: &[SessionConfigChoice],
) -> Option<ModeSelection> {
    let policy = match requested {
        ApprovalPolicy::Auto if native_choice(ApprovalPolicy::Auto, choices).is_none() => {
            ApprovalPolicy::Manual
        }
        _ => requested,
    };
    if let Some(choice) = native_choice(policy, choices) {
        return Some(ModeSelection::native(choice, policy));
    }
    if policy != ApprovalPolicy::Auto
        && let Some(asking) = native_choice(ApprovalPolicy::Manual, choices)
    {
        return Some(ModeSelection::client_policy(policy, asking));
    }
    let (choice, fit) = closest_mode(policy, current, choices)?;
    Some(if fit.leaves_decisions_to_client() {
        ModeSelection::client_policy(policy, choice)
    } else {
        ModeSelection::native(choice, policy)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ModeFit {
    WithinPolicy,
    ReadOnly,
    HarnessDefined,
    Looser(ApprovalPolicy),
    OnlyChosenByName,
}

impl ModeFit {
    fn of(policy: ApprovalPolicy, choice: &SessionConfigChoice) -> Self {
        match ModeMeaning::of(choice) {
            ModeMeaning::Approval(native) if native <= policy => Self::WithinPolicy,
            ModeMeaning::Approval(native) => Self::Looser(native),
            ModeMeaning::ReadOnly => Self::ReadOnly,
            ModeMeaning::OnlyChosenByName => Self::OnlyChosenByName,
            ModeMeaning::HarnessDefined => Self::HarnessDefined,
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
    let best = rated().min_by_key(|(_, fit)| *fit)?;
    let active = rated().find(|(choice, _)| Some(choice.value.as_str()) == current);
    active
        .filter(|(_, fit)| fit.leaves_decisions_to_client() || *fit == best.1)
        .or(Some(best))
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
