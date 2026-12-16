use std::collections::HashSet;

use acpc_protocol::native_sessions::{NativeSession, NativeSessionPage};
use acpc_protocol::negotiation::{self, Capabilities, Negotiated, Version};
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use serde_json::{Value, json};

use crate::peer::Peer;
use crate::session::Session;

const MAX_LIST_PAGES: usize = 64;
const MAX_LIST_SESSIONS: usize = 4096;
const MAX_REPLAY_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPLAY_RECORDS: usize = 4096;

pub struct NativeConnection {
    peer: Peer,
    negotiated: Negotiated,
    forms: bool,
}

impl NativeConnection {
    pub async fn open(peer: Peer) -> anyhow::Result<Self> {
        Self::open_with_forms(peer, false).await
    }

    pub async fn open_with_forms(mut peer: Peer, forms: bool) -> anyhow::Result<Self> {
        let initialize_response = match peer
            .call("initialize", negotiation::initialize(forms))
            .await
        {
            Ok(response) => response,
            Err(error) => {
                peer.shutdown().await;
                return Err(error);
            }
        };
        let negotiated = match negotiation::negotiate(&initialize_response) {
            Ok(negotiated) => negotiated,
            Err(error) => {
                peer.shutdown().await;
                return Err(anyhow!(error));
            }
        };
        if !negotiated.capabilities.sessions {
            peer.shutdown().await;
            bail!("agent does not support sessions");
        }
        Ok(Self {
            peer,
            negotiated,
            forms,
        })
    }

    pub fn capabilities(&self) -> Capabilities {
        self.negotiated.capabilities
    }

    pub async fn shutdown(self) {
        self.peer.shutdown().await;
    }

    pub async fn list_sessions(&mut self, wire_cwd: &str) -> anyhow::Result<Vec<NativeSession>> {
        ensure!(
            self.negotiated.capabilities.list,
            "agent does not support native session listing"
        );
        ensure!(
            absolute_wire_path(wire_cwd),
            "session cwd must be an absolute wire path"
        );
        let mut cursor = None;
        let mut cursors = HashSet::new();
        let mut sessions = Vec::new();
        for _ in 0..MAX_LIST_PAGES {
            let params = match &cursor {
                Some(cursor) => json!({"cwd":wire_cwd,"cursor":cursor}),
                None => json!({"cwd":wire_cwd}),
            };
            let response = self.peer.call("session/list", params).await?;
            let page: NativeSessionPage = serde_json::from_value(response)
                .map_err(|_| anyhow!("invalid native session list"))?;
            if sessions.len() + page.sessions.len() > MAX_LIST_SESSIONS {
                bail!("native session list exceeds the local list limit");
            }
            for session in page.sessions {
                ensure!(
                    !session.session_id.is_empty() && absolute_wire_path(&session.cwd),
                    "native session list contains an invalid session"
                );
                sessions.push(session);
            }
            let Some(next_cursor) = page.next_cursor else {
                return Ok(sessions);
            };
            ensure!(
                cursors.insert(next_cursor.clone()),
                "native session list repeated a cursor"
            );
            cursor = Some(next_cursor);
        }
        bail!("native session list exceeds the local page limit")
    }

    pub async fn new_session(self, wire_cwd: &str) -> anyhow::Result<Session> {
        self.new_session_with_context(wire_cwd, None, &[]).await
    }

    pub async fn new_session_with_context(
        self,
        wire_cwd: &str,
        handoff: Option<&str>,
        additional_dirs: &[String],
    ) -> anyhow::Result<Session> {
        if !absolute_wire_path(wire_cwd)
            || additional_dirs.iter().any(|path| !absolute_wire_path(path))
        {
            self.shutdown().await;
            bail!("session cwd must be an absolute wire path");
        }
        if handoff.is_some() && !self.negotiated.capabilities.system_prompt {
            self.shutdown().await;
            bail!("agent does not support handoff context");
        }
        let capabilities = self.negotiated.capabilities;
        let Self {
            mut peer,
            negotiated,
            forms,
        } = self;
        let mut params = json!({"cwd":wire_cwd,"mcpServers":[]});
        if let Some(handoff) = handoff {
            params["systemPrompt"] =
                json!({"mode":"append","content":[{"type":"text","text":handoff}]});
        }
        if capabilities.additional_directories && !additional_dirs.is_empty() {
            params["additionalDirectories"] = json!(additional_dirs);
        }
        let mut control_updates = Vec::new();
        let created = peer
            .call_with_updates("session/new", params, |update_method, update_params| {
                if let Some(update) = control_update(update_method, update_params) {
                    control_updates.push(update);
                }
                Ok(())
            })
            .await;
        match created {
            Ok(created) => {
                let native_id = created
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .filter(|session_id| !session_id.is_empty())
                    .map(str::to_owned);
                match native_id {
                    Some(native_id) => Ok(Session::new(peer, negotiated, native_id, forms)
                        .with_control_updates(&control_updates)
                        .with_controls(&created)),
                    None => {
                        peer.shutdown().await;
                        Err(anyhow!("session/new did not return a nonempty sessionId"))
                    }
                }
            }
            Err(error) => {
                peer.shutdown().await;
                Err(error)
            }
        }
    }

    fn attachment_request(
        &self,
        wire_cwd: &str,
        native_id: &str,
        replay: bool,
    ) -> anyhow::Result<(&'static str, Value)> {
        ensure!(
            absolute_wire_path(wire_cwd) && !native_id.is_empty(),
            "invalid native session attachment"
        );
        let version = self.negotiated.version;
        let capabilities = self.negotiated.capabilities;
        let (method, mut params) = if version == Version::V2 && capabilities.resume {
            let params = if replay {
                json!({"replayFrom":{"type":"start"}})
            } else {
                json!({})
            };
            ("session/resume", params)
        } else if version == Version::V1 && capabilities.load {
            ("session/load", json!({}))
        } else if version == Version::V1 && capabilities.resume {
            ("session/resume", json!({}))
        } else {
            bail!("agent cannot attach to native sessions");
        };
        params["cwd"] = json!(wire_cwd);
        params["sessionId"] = json!(native_id);
        params["mcpServers"] = json!([]);
        Ok((method, params))
    }

    pub async fn import_session(
        self,
        wire_cwd: &str,
        native_id: &str,
    ) -> anyhow::Result<(Session, Vec<Value>)> {
        let request = match self.attachment_request(wire_cwd, native_id, true) {
            Ok(request) => request,
            Err(error) => {
                self.shutdown().await;
                return Err(error);
            }
        };
        let (method, params) = request;
        let Self {
            mut peer,
            negotiated,
            forms,
        } = self;
        let mut replayed_updates = Vec::new();
        let mut control_updates = Vec::new();
        let mut replayed_bytes = 0usize;
        let result = peer
            .call_with_updates(method, params, |update_method, update_params| {
                if update_method != "session/update"
                    || update_params.get("sessionId").and_then(Value::as_str) != Some(native_id)
                {
                    return Ok(());
                }
                let Some(update) = update_params
                    .get("update")
                    .filter(|value| value.is_object())
                else {
                    return Ok(());
                };
                let kind = update
                    .get("sessionUpdate")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if matches!(
                    kind,
                    "available_commands_update" | "current_model_update" | "config_option_update"
                ) {
                    control_updates.push(update.clone());
                    return Ok(());
                }
                if !matches!(
                    kind,
                    "user_message_chunk"
                        | "agent_message_chunk"
                        | "agent_thought_chunk"
                        | "tool_call"
                        | "tool_call_update"
                        | "plan"
                        | "plan_update"
                        | "user_message"
                        | "agent_message"
                ) {
                    return Ok(());
                }
                let serialized = serde_json::to_string(update)
                    .map_err(|_| anyhow!("invalid native session replay update"))?;
                replayed_bytes = replayed_bytes
                    .checked_add(serialized.len())
                    .ok_or_else(|| {
                        anyhow!("native session replay exceeds the local import limit")
                    })?;
                if replayed_bytes > MAX_REPLAY_BYTES || replayed_updates.len() >= MAX_REPLAY_RECORDS
                {
                    bail!("native session replay exceeds the local import limit");
                }
                replayed_updates.push(update.clone());
                Ok(())
            })
            .await;
        match result {
            Ok(response) => Ok((
                Session::new(peer, negotiated, native_id.to_owned(), forms)
                    .with_control_updates(&control_updates)
                    .with_controls(&response),
                replayed_updates,
            )),
            Err(error) => {
                peer.shutdown().await;
                Err(error)
            }
        }
    }

    pub async fn resume_session(self, wire_cwd: &str, native_id: &str) -> anyhow::Result<Session> {
        let request = match self.attachment_request(wire_cwd, native_id, false) {
            Ok(request) => request,
            Err(error) => {
                self.shutdown().await;
                return Err(error);
            }
        };
        let (method, params) = request;
        let Self {
            mut peer,
            negotiated,
            forms,
        } = self;
        let mut state = None::<String>;
        let mut control_updates = Vec::new();
        let result = peer
            .call_with_updates(method, params, |update_method, update_params| {
                if update_method != "session/update"
                    || update_params.get("sessionId").and_then(Value::as_str) != Some(native_id)
                {
                    return Ok(());
                }
                let Some(update) = update_params
                    .get("update")
                    .filter(|value| value.is_object())
                else {
                    return Ok(());
                };
                let kind = update
                    .get("sessionUpdate")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if matches!(
                    kind,
                    "available_commands_update" | "current_model_update" | "config_option_update"
                ) {
                    control_updates.push(update.clone());
                }
                if kind == "state_update" {
                    state = update
                        .get("state")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                Ok(())
            })
            .await;
        match result {
            Ok(_) if negotiated.version == Version::V2 && state.as_deref() != Some("idle") => {
                peer.shutdown().await;
                match state.as_deref() {
                    Some(_) => Err(anyhow!("native session is not idle")),
                    None => Err(anyhow!("native session state is unavailable")),
                }
            }
            Ok(response) => Ok(Session::new(peer, negotiated, native_id.to_owned(), forms)
                .with_control_updates(&control_updates)
                .with_controls(&response)),
            Err(error) => {
                peer.shutdown().await;
                Err(error)
            }
        }
    }
}

fn control_update(method: &str, params: &Value) -> Option<Value> {
    if method != "session/update" {
        return None;
    }
    let update = params.get("update").filter(|value| value.is_object())?;
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");
    matches!(
        kind,
        "available_commands_update" | "current_model_update" | "config_option_update"
    )
    .then(|| update.clone())
}
