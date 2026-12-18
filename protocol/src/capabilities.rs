use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MODEL_SEARCH_GUIDANCE: &str = "No models advertised by this harness yet.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionModel {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCommand {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionConfigChoice {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionConfigOptionKind {
    Select {
        current_value: String,
        options: Vec<SessionConfigChoice>,
    },
    Boolean {
        current_value: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionConfigOption {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub kind: SessionConfigOptionKind,
}

impl SessionConfigOption {
    pub fn current_value_str(&self) -> Option<&str> {
        match &self.kind {
            SessionConfigOptionKind::Select { current_value, .. } => Some(current_value),
            SessionConfigOptionKind::Boolean { .. } => None,
        }
    }

    pub fn select_options(&self) -> Option<&[SessionConfigChoice]> {
        match &self.kind {
            SessionConfigOptionKind::Select { options, .. } => Some(options),
            SessionConfigOptionKind::Boolean { .. } => None,
        }
    }

    pub fn has_select_value(&self, value: &str) -> bool {
        self.select_options()
            .is_some_and(|options| options.iter().any(|option| option.value == value))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionControls {
    #[serde(default)]
    pub models: Vec<SessionModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_config_id: Option<String>,
    #[serde(default)]
    pub config_options: Vec<SessionConfigOption>,
    #[serde(default)]
    pub commands: Vec<SessionCommand>,
    #[serde(default)]
    pub supports_research: bool,
    #[serde(default)]
    pub mode_uses_v1_rpc: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSearchResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<String>,
    pub matches: Vec<SessionModel>,
    pub total_available: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResearchDepth {
    Quick,
    Standard,
    Deep,
}

impl ResearchDepth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Standard => "standard",
            Self::Deep => "deep",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "quick" => Some(Self::Quick),
            "standard" => Some(Self::Standard),
            "deep" => Some(Self::Deep),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessLoginConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HarnessLoginStatus {
    Pending,
    AwaitingUser {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        message: String,
    },
    Succeeded {
        message: String,
    },
    Failed {
        message: String,
    },
}

impl SessionControls {
    pub fn apply_session_response(&mut self, value: &Value) {
        if let Some(models) = value.get("models") {
            self.apply_models_value(models);
        }
        if let Some(options) = value.get("configOptions").and_then(Value::as_array) {
            self.apply_config_options(options);
        }
        if let Some(modes) = value.get("modes") {
            self.apply_modes_value(modes);
        }
        if let Some(commands) = value.get("availableCommands").and_then(Value::as_array) {
            self.set_commands(parse_commands(commands));
        }
    }

    pub fn apply_session_update(&mut self, update: &Value) {
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "available_commands_update" => {
                if let Some(commands) = update.get("availableCommands").and_then(Value::as_array) {
                    self.set_commands(parse_commands(commands));
                }
            }
            "current_model_update" => {
                if let Some(model_id) = update
                    .get("currentModelId")
                    .or_else(|| update.get("modelId"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                {
                    self.current_model = Some(model_id.to_owned());
                }
            }
            "current_mode_update" => {
                if let Some(mode_id) = update
                    .get("currentModeId")
                    .or_else(|| update.get("modeId"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    && let Some(option_id) = self.mode_option().map(|option| option.id.clone())
                {
                    self.note_config_value(&option_id, mode_id);
                }
            }
            "config_option_update" => {
                if let Some(models) = update.get("models") {
                    self.apply_models_value(models);
                }
                if let Some(options) = update.get("configOptions").and_then(Value::as_array) {
                    self.apply_config_options(options);
                }
            }
            _ => {}
        }
    }

    pub fn search_models(&self, query: &str) -> ModelSearchResult {
        filter_models(&self.models, self.current_model.as_deref(), query)
    }

    pub fn model_option(&self) -> Option<&SessionConfigOption> {
        self.find_option_by_category("model")
    }

    pub fn thought_level_option(&self) -> Option<&SessionConfigOption> {
        self.find_option_by_category("thought_level")
    }

    pub fn mode_option(&self) -> Option<&SessionConfigOption> {
        self.find_option_by_category("mode")
    }

    fn find_option_by_category(&self, target: &str) -> Option<&SessionConfigOption> {
        self.config_options
            .iter()
            .find(|option| {
                option
                    .category
                    .as_deref()
                    .is_some_and(|category| category.eq_ignore_ascii_case(target))
            })
            .or_else(|| {
                self.config_options.iter().find(|option| {
                    option.category.is_none() && option.id.eq_ignore_ascii_case(target)
                })
            })
    }

    pub fn effective_mode_choices(&self) -> (Vec<SessionConfigChoice>, bool) {
        if let Some(choices) = self
            .mode_option()
            .and_then(SessionConfigOption::select_options)
            .filter(|choices| !choices.is_empty())
        {
            (choices.to_vec(), true)
        } else {
            (crate::approval_mode::client_mode_choices(), false)
        }
    }

    pub fn note_config_value(&mut self, config_id: &str, value: &str) {
        if let Some(option) = self
            .config_options
            .iter_mut()
            .find(|option| option.id == config_id)
            && let SessionConfigOptionKind::Select { current_value, .. } = &mut option.kind
        {
            *current_value = value.to_owned();
        }
    }

    fn apply_config_options(&mut self, options: &[Value]) {
        let preserved_v1_mode = if self.mode_uses_v1_rpc {
            self.mode_option().cloned()
        } else {
            None
        };
        self.config_options = options.iter().filter_map(parse_config_option).collect();
        if self.mode_option().is_some() {
            self.mode_uses_v1_rpc = false;
        } else if let Some(v1_mode) = preserved_v1_mode {
            self.config_options.push(v1_mode);
        }
        let Some(model_option) = self.model_option().cloned() else {
            return;
        };
        self.model_config_id = Some(model_option.id.clone());
        if let Some(current) = model_option
            .current_value_str()
            .filter(|value| !value.is_empty())
        {
            self.current_model = Some(current.to_owned());
        }
        if let Some(choices) = model_option.select_options()
            && !choices.is_empty()
        {
            self.models = choices
                .iter()
                .map(|choice| SessionModel {
                    id: choice.value.clone(),
                    name: choice.name.clone(),
                    description: choice.description.clone(),
                })
                .collect();
        }
    }

    fn apply_modes_value(&mut self, modes: &Value) {
        if let Some(id) = self.mode_option().map(|option| option.id.clone()) {
            if let Some(current) = modes
                .get("currentModeId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                self.note_config_value(&id, current);
            }
            return;
        }
        if let Some(option) = crate::approval_mode::parse_v1_modes_option(modes) {
            self.mode_uses_v1_rpc = true;
            self.config_options.push(option);
        }
    }

    fn apply_models_value(&mut self, models: &Value) {
        if let Some(current) = models
            .get("currentModelId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            self.current_model = Some(current.to_owned());
        }
        let list = models
            .get("availableModels")
            .and_then(Value::as_array)
            .or_else(|| models.as_array());
        if let Some(list) = list {
            let mut parsed = Vec::new();
            for item in list {
                let Some(id) = item
                    .get("modelId")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                else {
                    continue;
                };
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .unwrap_or(id);
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned);
                parsed.push(SessionModel {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    description,
                });
            }
            self.models = parsed;
        }
    }

    fn set_commands(&mut self, commands: Vec<SessionCommand>) {
        self.supports_research = commands
            .iter()
            .any(|command| command.name == "research" || command.name == "/research");
        self.commands = commands;
    }
}

pub fn filter_models(
    models: &[SessionModel],
    current_model: Option<&str>,
    query: &str,
) -> ModelSearchResult {
    let trimmed = query.trim();
    if models.is_empty() {
        return ModelSearchResult {
            guidance: Some(MODEL_SEARCH_GUIDANCE.to_owned()),
            matches: Vec::new(),
            total_available: 0,
        };
    }
    if trimmed.is_empty() {
        let mut ordered: Vec<SessionModel> = models.iter().take(100).cloned().collect();
        if let Some(current) = current_model
            && let Some(pos) = ordered.iter().position(|model| model.id == current)
            && pos > 0
        {
            let active = ordered.remove(pos);
            ordered.insert(0, active);
        }
        return ModelSearchResult {
            guidance: None,
            matches: ordered,
            total_available: models.len(),
        };
    }
    let needle = trimmed.to_ascii_lowercase();
    let mut scored: Vec<(u8, usize, &SessionModel)> = models
        .iter()
        .enumerate()
        .filter_map(|(idx, model)| {
            let rank = model_match_rank(model, &needle)?;
            Some((rank, idx, model))
        })
        .collect();
    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    let matches = scored
        .into_iter()
        .take(50)
        .map(|(_, _, model)| model.clone())
        .collect();
    ModelSearchResult {
        guidance: None,
        matches,
        total_available: models.len(),
    }
}

fn model_match_rank(model: &SessionModel, needle: &str) -> Option<u8> {
    let id_lower = model.id.to_ascii_lowercase();
    let name_lower = model.name.to_ascii_lowercase();
    if id_lower == needle || name_lower == needle {
        return Some(0);
    }
    if id_lower.starts_with(needle) || name_lower.starts_with(needle) {
        return Some(1);
    }
    if id_lower.contains(needle) || name_lower.contains(needle) {
        return Some(2);
    }
    if model
        .description
        .as_deref()
        .is_some_and(|desc| desc.to_ascii_lowercase().contains(needle))
    {
        return Some(3);
    }
    if is_subsequence(needle, &id_lower) || is_subsequence(needle, &name_lower) {
        return Some(4);
    }
    None
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = needle.chars();
    let Some(mut expected) = chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == expected {
            match chars.next() {
                Some(next) => expected = next,
                None => return true,
            }
        }
    }
    false
}

fn parse_config_option(item: &Value) -> Option<SessionConfigOption> {
    let id = item
        .get("configId")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())?;
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(id);
    let description = item
        .get("description")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let category = item
        .get("category")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let declared_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let current = item.get("currentValue");
    let has_options = item.get("options").and_then(Value::as_array).is_some();
    let kind = if declared_type == "boolean" || current.is_some_and(Value::is_boolean) {
        current
            .and_then(Value::as_bool)
            .map(|current_value| SessionConfigOptionKind::Boolean { current_value })?
    } else if declared_type == "select" || declared_type.is_empty() || has_options {
        let mut choices = Vec::new();
        if let Some(raw_options) = item.get("options").and_then(Value::as_array) {
            collect_config_choices(raw_options, None, &mut choices);
        }
        let current_value = current
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| choices.first().map(|choice| choice.value.clone()))?;
        SessionConfigOptionKind::Select {
            current_value,
            options: choices,
        }
    } else {
        return None;
    };
    Some(SessionConfigOption {
        id: id.to_owned(),
        name: name.to_owned(),
        description,
        category,
        kind,
    })
}

fn collect_config_choices(
    items: &[Value],
    inherited_group: Option<&str>,
    out: &mut Vec<SessionConfigChoice>,
) {
    for item in items {
        let own_group = item
            .get("groupId")
            .or_else(|| item.get("group"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                item.get("name")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty() && item.get("options").is_some())
            });
        let group = own_group.or(inherited_group);
        if let Some(nested) = item.get("options").and_then(Value::as_array) {
            collect_config_choices(nested, group, out);
            continue;
        }
        let Some(value) = item
            .get("value")
            .or_else(|| item.get("modelId"))
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if out.iter().any(|existing| existing.value == value) {
            continue;
        }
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
        out.push(SessionConfigChoice {
            value: value.to_owned(),
            name: name.to_owned(),
            description,
            group: group.map(str::to_owned),
        });
    }
}

pub fn format_research_command(depth: ResearchDepth, topic: &str) -> String {
    format!("/research --depth {} {}", depth.as_str(), topic.trim())
}

fn parse_commands(items: &[Value]) -> Vec<SessionCommand> {
    let mut commands = Vec::new();
    for item in items {
        let Some(name) = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let input_hint = item
            .get("input")
            .and_then(|value| value.get("hint"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        commands.push(SessionCommand {
            name: name.trim_start_matches('/').to_owned(),
            description,
            input_hint,
        });
    }
    commands
}
