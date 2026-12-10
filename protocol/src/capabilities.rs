use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MODEL_SEARCH_GUIDANCE: &str = "Type a model name or ID to search available models.";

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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionControls {
    #[serde(default)]
    pub models: Vec<SessionModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_model: Option<String>,
    #[serde(default)]
    pub commands: Vec<SessionCommand>,
    #[serde(default)]
    pub supports_research: bool,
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
            "config_option_update" => {
                if let Some(models) = update.get("models") {
                    self.apply_models_value(models);
                }
            }
            _ => {}
        }
    }

    pub fn search_models(&self, query: &str) -> ModelSearchResult {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return ModelSearchResult {
                guidance: Some(MODEL_SEARCH_GUIDANCE.to_owned()),
                matches: Vec::new(),
                total_available: self.models.len(),
            };
        }
        let needle = trimmed.to_ascii_lowercase();
        let matches = self
            .models
            .iter()
            .filter(|model| {
                model.id.to_ascii_lowercase().contains(&needle)
                    || model.name.to_ascii_lowercase().contains(&needle)
                    || model.description.as_deref().is_some_and(|description| {
                        description.to_ascii_lowercase().contains(&needle)
                    })
            })
            .take(50)
            .cloned()
            .collect();
        ModelSearchResult {
            guidance: None,
            matches,
            total_available: self.models.len(),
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
