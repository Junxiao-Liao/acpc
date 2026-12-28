use acpc_protocol::approval_mode::{
    ApprovalPolicy, classify_mode_id, match_requested_mode, select_mode,
};
use acpc_protocol::capabilities::{SessionConfigChoice, SessionConfigOption};
use acpc_protocol::events::Event;
use acpc_protocol::negotiation::Version;
use anyhow::{anyhow, ensure};
use rust_i18n::t;
use serde_json::{Value, json};

use crate::session::{ChosenMode, Session};
use crate::session_notice::session_notice;
use crate::strings::session_controls::{
    CONFIG_OPTION_EMPTY, MODE_ID_EMPTY, MODE_NOT_ADVERTISED, MODEL_ECHO_MISMATCH, MODEL_ID_EMPTY,
    MODEL_NOT_OFFERED, NAMELESS_MODE_NOT_AS_STRICT, NO_MODE_AS_STRICT, THOUGHT_LEVEL_EMPTY,
    THOUGHT_LEVEL_OPTION_MISSING, THOUGHT_LEVEL_UNAVAILABLE,
};

impl Session {
    pub async fn set_model(&mut self, model_id: &str) -> anyhow::Result<()> {
        let model_id = model_id.trim();
        ensure!(!model_id.is_empty(), t!(MODEL_ID_EMPTY).to_string());
        ensure!(
            self.controls.offers_model(model_id),
            t!(MODEL_NOT_OFFERED, model = model_id).into_owned()
        );
        let prefer_config = self.controls.model_config_id.is_some()
            || (self.controls.models.is_empty() && self.negotiated.version == Version::V2);
        if prefer_config {
            let config_id = self
                .controls
                .model_config_id
                .clone()
                .unwrap_or_else(|| "model".to_owned());
            match self.call_config_option(&config_id, model_id).await {
                Ok(response) => {
                    if let Some(echo) = model_echo(&response)
                        && echo != model_id
                    {
                        return Err(model_echo_mismatch(&echo, model_id));
                    }
                    self.controls.apply_session_response(&response);
                    self.controls.current_model = Some(model_id.to_owned());
                    return Ok(());
                }
                Err(error) if is_method_not_found(&error) => {}
                Err(error) => return Err(error),
            }
            self.call_with_control_updates(
                "session/set_model",
                json!({"sessionId": self.native_id, "modelId": model_id}),
            )
            .await?;
            self.controls.current_model = Some(model_id.to_owned());
            return Ok(());
        }
        match self
            .call_with_control_updates(
                "session/set_model",
                json!({"sessionId": self.native_id, "modelId": model_id}),
            )
            .await
        {
            Ok(_) => {
                self.controls.current_model = Some(model_id.to_owned());
                Ok(())
            }
            Err(error) if is_method_not_found(&error) => {
                let response = self.call_config_option("model", model_id).await?;
                if let Some(echo) = model_echo(&response)
                    && echo != model_id
                {
                    return Err(model_echo_mismatch(&echo, model_id));
                }
                self.controls.apply_session_response(&response);
                self.controls.current_model = Some(model_id.to_owned());
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    async fn call_with_control_updates(
        &mut self,
        method: &str,
        params: Value,
    ) -> anyhow::Result<Value> {
        let native_id = self.native_id.clone();
        let mut control_updates = Vec::new();
        let response = self
            .peer
            .call_with_updates(method, params, |update_method, update_params| {
                if update_method != "session/update"
                    || update_params.get("sessionId").and_then(Value::as_str)
                        != Some(native_id.as_str())
                {
                    return Ok(());
                }
                let Some(update) = update_params
                    .get("update")
                    .filter(|value| value.is_object())
                else {
                    return Ok(());
                };
                if matches!(
                    update.get("sessionUpdate").and_then(Value::as_str),
                    Some(
                        "available_commands_update"
                            | "current_model_update"
                            | "current_mode_update"
                            | "config_option_update"
                    )
                ) {
                    control_updates.push(update.clone());
                }
                Ok(())
            })
            .await?;
        for update in &control_updates {
            self.controls.apply_session_update(update);
        }
        Ok(response)
    }

    async fn call_config_option(&mut self, config_id: &str, value: &str) -> anyhow::Result<Value> {
        let params = if self.negotiated.version == Version::V2 {
            json!({
                "sessionId": self.native_id,
                "configId": config_id,
                "type": "id",
                "value": value,
            })
        } else {
            json!({
                "sessionId": self.native_id,
                "configId": config_id,
                "value": value,
            })
        };
        self.call_with_control_updates("session/set_config_option", params)
            .await
    }

    pub async fn set_config_option(&mut self, config_id: &str, value: &str) -> anyhow::Result<()> {
        let config_id = config_id.trim();
        let value = value.trim();
        ensure!(
            !config_id.is_empty() && !value.is_empty(),
            t!(CONFIG_OPTION_EMPTY).to_string()
        );
        let response = self.call_config_option(config_id, value).await?;
        let returned_options = response.get("configOptions").and_then(Value::as_array);
        self.controls.apply_session_response(&response);
        if returned_options.is_none() {
            self.controls.note_config_value(config_id, value);
        }
        Ok(())
    }

    pub async fn set_thought_level(&mut self, level: &str) -> anyhow::Result<()> {
        let level = level.trim();
        ensure!(!level.is_empty(), t!(THOUGHT_LEVEL_EMPTY).to_string());
        let option = self
            .controls
            .thought_level_option()
            .cloned()
            .ok_or_else(|| anyhow!(t!(THOUGHT_LEVEL_OPTION_MISSING).to_string()))?;
        ensure!(
            option.has_select_value(level),
            t!(THOUGHT_LEVEL_UNAVAILABLE).to_string()
        );
        self.set_config_option(&option.id, level).await
    }

    fn remember_mode(&mut self, in_effect: String, policy: ApprovalPolicy) -> String {
        self.chosen_mode = Some(ChosenMode {
            in_effect: in_effect.clone(),
            policy,
        });
        in_effect
    }

    pub fn decision_policy(&self) -> ApprovalPolicy {
        self.chosen_mode.as_ref().map_or_default(|chosen| {
            self.controls
                .classify_mode(&chosen.in_effect)
                .min(chosen.policy)
        })
    }

    pub fn looser_mode_event(&self) -> Option<Event> {
        self.looser_mode_notice().map(|message| Event::AgentUpdate {
            update: session_notice(message),
        })
    }

    pub fn looser_mode_notice(&self) -> Option<String> {
        self.notice_if_looser_than(self.chosen_mode.as_ref()?.policy)
    }

    pub(crate) fn notice_if_looser_than(&self, policy: ApprovalPolicy) -> Option<String> {
        let chosen = self.chosen_mode.as_ref()?;
        if self.controls.classify_mode(&chosen.in_effect) <= policy {
            return None;
        }
        let mode = self
            .native_modes()
            .iter()
            .find(|choice| choice.value == chosen.in_effect);
        let chosen = policy.label();
        let notice = match mode {
            Some(mode) => t!(NO_MODE_AS_STRICT, chosen = chosen, mode = mode.name),
            None => t!(NAMELESS_MODE_NOT_AS_STRICT, chosen = chosen),
        };
        Some(notice.into_owned())
    }

    pub async fn set_mode_or_manual_fallback(&mut self, mode_id: &str) -> anyhow::Result<String> {
        let recognized = ApprovalPolicy::parse(mode_id).is_some()
            || match_requested_mode(mode_id, self.native_modes()).is_some();
        if recognized {
            self.set_mode(mode_id).await
        } else {
            self.set_mode(ApprovalPolicy::Manual.as_str()).await
        }
    }

    fn native_modes(&self) -> &[SessionConfigChoice] {
        self.controls
            .mode_option()
            .and_then(SessionConfigOption::select_options)
            .unwrap_or_default()
    }

    pub async fn set_mode(&mut self, mode_id: &str) -> anyhow::Result<String> {
        let mode_id = mode_id.trim();
        ensure!(!mode_id.is_empty(), t!(MODE_ID_EMPTY).to_string());
        let Some(option) = self
            .controls
            .mode_option()
            .filter(|_| !self.native_modes().is_empty())
            .cloned()
        else {
            let mode = client_only_mode(mode_id);
            let policy = classify_mode_id(&mode);
            return Ok(self.remember_mode(mode, policy));
        };
        let selection = select_mode(mode_id, option.current_value_str(), self.native_modes())
            .ok_or_else(|| anyhow!(t!(MODE_NOT_ADVERTISED).to_string()))?;
        if option.current_value_str() != Some(selection.native_mode.as_str()) {
            self.request_native_mode(&option, &selection.native_mode)
                .await?;
        }
        Ok(self.remember_mode(selection.mode_in_effect, selection.chosen_policy))
    }

    async fn request_native_mode(
        &mut self,
        option: &SessionConfigOption,
        native_mode: &str,
    ) -> anyhow::Result<()> {
        if self.controls.mode_uses_v1_rpc {
            return match self.call_set_mode(option, native_mode).await {
                Err(error) if is_method_not_found(&error) => {
                    self.set_config_option(&option.id, native_mode).await
                }
                outcome => outcome,
            };
        }
        match self.set_config_option(&option.id, native_mode).await {
            Err(error) if is_method_not_found(&error) || is_invalid_params(&error) => {
                self.call_set_mode(option, native_mode).await
            }
            outcome => outcome,
        }
    }

    async fn call_set_mode(
        &mut self,
        option: &SessionConfigOption,
        native_mode: &str,
    ) -> anyhow::Result<()> {
        let response = self
            .call_with_control_updates(
                "session/set_mode",
                json!({"sessionId": self.native_id, "modeId": native_mode}),
            )
            .await?;
        self.controls.apply_session_response(&response);
        let reported = self
            .controls
            .mode_option()
            .and_then(SessionConfigOption::current_value_str);
        if reported == option.current_value_str() {
            self.controls.note_config_value(&option.id, native_mode);
        }
        Ok(())
    }
}

fn client_only_mode(mode_id: &str) -> String {
    match ApprovalPolicy::parse(mode_id) {
        Some(ApprovalPolicy::Auto) => ApprovalPolicy::Manual.as_str().to_owned(),
        Some(policy) => policy.as_str().to_owned(),
        None => mode_id.to_owned(),
    }
}

fn model_echo_mismatch(echo: &str, model_id: &str) -> anyhow::Error {
    anyhow!(t!(MODEL_ECHO_MISMATCH, echo = echo, model_id = model_id).to_string())
}

fn model_echo(response: &Value) -> Option<String> {
    if let Some(current) = response
        .get("models")
        .and_then(|models| models.get("currentModelId"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        return Some(current.to_owned());
    }
    response
        .get("configOptions")
        .and_then(Value::as_array)?
        .iter()
        .filter(|option| {
            let category = option.get("category").and_then(Value::as_str).unwrap_or("");
            let id = option
                .get("id")
                .or_else(|| option.get("configId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            category.eq_ignore_ascii_case("model")
                || (category.is_empty() && id.eq_ignore_ascii_case("model"))
        })
        .find_map(|option| {
            option
                .get("currentValue")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

fn is_method_not_found(error: &anyhow::Error) -> bool {
    error.to_string().contains("-32601")
}

fn is_invalid_params(error: &anyhow::Error) -> bool {
    error.to_string().contains("-32602")
}
