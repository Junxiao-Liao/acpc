use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use acpc_protocol::native_sessions::{NativeSession, NativeSessionPage};
use acpc_protocol::negotiation::{self, Capabilities, Negotiated, Version};
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use serde_json::{Map, Value, json};

use crate::native_delegation::{initialize, start_harness};
use crate::orchestration::control::SessionDelegation;
use crate::peer::Peer;
use crate::registry::Harness;
use crate::session::Session;
use crate::session_delegation::redacted_delegation_error;
use crate::strings::native_connection::{
    ATTACH_UNSUPPORTED, CURSOR_REPEATED, CWD_NOT_ABSOLUTE, HANDOFF_UNSUPPORTED, INVALID_ATTACHMENT,
    INVALID_LIST, INVALID_LIST_ENTRY, LIST_LIMIT, LIST_UNSUPPORTED, MCP_UNSUPPORTED,
    MISSING_SESSION_ID, PAGE_LIMIT, SESSION_NOT_IDLE, SESSIONS_UNSUPPORTED, STATE_UNAVAILABLE,
};
use crate::transport::WireTransport;

const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);

const MAX_LIST_PAGES: usize = 64;
const MAX_LIST_SESSIONS: usize = 4096;

pub struct NewSession<'a> {
    pub wire_cwd: &'a str,
    pub context: Option<&'a str>,
    pub additional_directories: &'a [String],
    pub delegation: Option<SessionDelegation>,
}

impl<'a> NewSession<'a> {
    pub fn in_directory(wire_cwd: &'a str) -> Self {
        Self {
            wire_cwd,
            context: None,
            additional_directories: &[],
            delegation: None,
        }
    }
}

pub struct NativeConnection {
    peer: Peer,
    negotiated: Negotiated,
    forms: bool,
}

impl NativeConnection {
    pub async fn launch(harness: &Harness, local_cwd: &Path, forms: bool) -> anyhow::Result<Self> {
        let (peer, response) =
            Box::pin(start_harness(harness, local_cwd, forms, INITIALIZE_TIMEOUT)).await?;
        Self::negotiated(peer, &response, forms).await
    }

    pub async fn open(transport: WireTransport, forms: bool) -> anyhow::Result<Self> {
        let (peer, response) = Box::pin(initialize(transport, forms, INITIALIZE_TIMEOUT)).await?;
        Self::negotiated(peer, &response, forms).await
    }

    async fn negotiated(peer: Peer, response: &Value, forms: bool) -> anyhow::Result<Self> {
        let negotiated = match negotiation::negotiate(response) {
            Ok(negotiated) => negotiated,
            Err(error) => {
                peer.shutdown().await;
                return Err(anyhow!(error));
            }
        };
        if !negotiated.capabilities.sessions {
            peer.shutdown().await;
            bail!(t!(SESSIONS_UNSUPPORTED).to_string());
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

    pub fn version(&self) -> Version {
        self.negotiated.version
    }

    pub async fn shutdown(self) {
        self.peer.shutdown().await;
    }

    pub async fn list_sessions(&mut self, wire_cwd: &str) -> anyhow::Result<Vec<NativeSession>> {
        ensure!(
            self.negotiated.capabilities.list,
            t!(LIST_UNSUPPORTED).to_string()
        );
        ensure!(
            absolute_wire_path(wire_cwd),
            t!(CWD_NOT_ABSOLUTE).to_string()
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
                .map_err(|_| anyhow!(t!(INVALID_LIST).to_string()))?;
            if sessions.len() + page.sessions.len() > MAX_LIST_SESSIONS {
                bail!(t!(LIST_LIMIT).to_string());
            }
            for session in page.sessions {
                ensure!(
                    !session.session_id.is_empty() && absolute_wire_path(&session.cwd),
                    t!(INVALID_LIST_ENTRY).to_string()
                );
                sessions.push(session);
            }
            let Some(next_cursor) = page.next_cursor else {
                return Ok(sessions);
            };
            ensure!(
                cursors.insert(next_cursor.clone()),
                t!(CURSOR_REPEATED).to_string()
            );
            cursor = Some(next_cursor);
        }
        bail!(t!(PAGE_LIMIT).to_string())
    }

    pub async fn new_session(self, request: NewSession<'_>) -> anyhow::Result<Session> {
        let params = match self.creation_params(&request) {
            Ok(params) => params,
            Err(error) => {
                self.shutdown().await;
                return Err(error);
            }
        };
        let first_prompt_note = self.first_prompt_note();
        let Self {
            mut peer,
            negotiated,
            forms,
        } = self;
        let mut control_updates = Vec::new();
        let created = peer
            .call_with_updates("session/new", params, |update_method, update_params| {
                control_updates.extend(control_update(update_method, update_params));
                Ok(())
            })
            .await;
        let created = match created {
            Ok(created) => created,
            Err(error) => {
                peer.shutdown().await;
                return Err(redacted_delegation_error(
                    request.delegation.as_ref(),
                    error,
                ));
            }
        };
        let native_id = created
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|session_id| !session_id.is_empty());
        let Some(native_id) = native_id else {
            peer.shutdown().await;
            bail!(t!(MISSING_SESSION_ID).to_string());
        };
        peer.bind_trace_session(native_id);
        Ok(Session::new(peer, negotiated, native_id.to_owned(), forms)
            .with_controls(&created)
            .with_first_prompt_note(first_prompt_note)
            .with_control_updates(&control_updates)
            .with_delegation(request.delegation))
    }

    fn native_delegation_note(&self) -> Option<&'static str> {
        self.peer
            .native_delegation()
            .instruction(self.negotiated.capabilities)
    }

    fn first_prompt_note(&self) -> Option<&'static str> {
        self.native_delegation_note()
            .filter(|_| !self.negotiated.capabilities.system_prompt)
    }

    fn creation_params(&self, request: &NewSession<'_>) -> anyhow::Result<Value> {
        let directories = request.additional_directories;
        ensure!(
            absolute_wire_path(request.wire_cwd)
                && directories.iter().all(|path| absolute_wire_path(path)),
            t!(CWD_NOT_ABSOLUTE).to_string()
        );
        let capabilities = self.negotiated.capabilities;
        let delegation = request.delegation.as_ref();
        let mut params = self.session_params(request.wire_cwd, request.context, delegation);
        ensure!(
            capabilities.system_prompt || !params.contains_key("systemPrompt"),
            t!(HANDOFF_UNSUPPORTED).to_string()
        );
        ensure!(
            capabilities.supports_mcp()
                || delegation.is_none_or(|delegation| delegation.mcp_servers.is_empty()),
            t!(MCP_UNSUPPORTED).to_string()
        );
        if capabilities.additional_directories && !directories.is_empty() {
            params.insert("additionalDirectories".to_owned(), json!(directories));
        }
        Ok(Value::Object(params))
    }

    fn session_params(
        &self,
        wire_cwd: &str,
        context: Option<&str>,
        delegation: Option<&SessionDelegation>,
    ) -> Map<String, Value> {
        let capabilities = self.negotiated.capabilities;
        let mcp_servers = delegation.map_or(&[][..], |delegation| &delegation.mcp_servers);
        let system_prompt = combined_system_prompt([
            delegation.and_then(|delegation| delegation.system_prompt.as_deref()),
            context,
            self.native_delegation_note()
                .filter(|_| capabilities.system_prompt),
        ]);
        let mut params = Map::new();
        params.insert("cwd".to_owned(), json!(wire_cwd));
        if self.negotiated.version == Version::V1 || !mcp_servers.is_empty() {
            params.insert("mcpServers".to_owned(), json!(mcp_servers));
        }
        if let Some(text) = system_prompt {
            params.insert(
                "systemPrompt".to_owned(),
                json!({"mode":"append","content":[{"type":"text","text":text}]}),
            );
        }
        if let Some(meta) = self.peer.native_delegation().session_meta(capabilities) {
            params.insert("_meta".to_owned(), meta);
        }
        params
    }

    fn attachment_request(
        &self,
        wire_cwd: &str,
        native_id: &str,
        delegation: Option<&SessionDelegation>,
    ) -> anyhow::Result<(&'static str, Value)> {
        ensure!(
            absolute_wire_path(wire_cwd) && !native_id.is_empty(),
            t!(INVALID_ATTACHMENT).to_string()
        );
        let version = self.negotiated.version;
        let capabilities = self.negotiated.capabilities;
        let method = if version == Version::V2 && capabilities.resume {
            "session/resume"
        } else if version == Version::V1 && capabilities.load {
            "session/load"
        } else if version == Version::V1 && capabilities.resume {
            "session/resume"
        } else {
            bail!(t!(ATTACH_UNSUPPORTED).to_string());
        };
        let mut params = self.session_params(wire_cwd, None, delegation);
        params.insert("sessionId".to_owned(), json!(native_id));
        Ok((method, Value::Object(params)))
    }

    pub async fn resume_session(
        self,
        wire_cwd: &str,
        native_id: &str,
        delegation: Option<SessionDelegation>,
    ) -> anyhow::Result<Session> {
        let request = self.attachment_request(wire_cwd, native_id, delegation.as_ref());
        let (method, params) = match request {
            Ok(request) => request,
            Err(error) => {
                self.shutdown().await;
                return Err(error);
            }
        };
        let first_prompt_note = self.first_prompt_note();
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
                control_updates.extend(control_update(update_method, update_params));
                let update = update_params.get("update").unwrap_or(&Value::Null);
                let kind = update.get("sessionUpdate").and_then(Value::as_str);
                if kind == Some("state_update") {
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
                    Some(_) => Err(NativeSessionNotIdle.into()),
                    None => Err(anyhow!(t!(STATE_UNAVAILABLE).to_string())),
                }
            }
            Ok(response) => {
                peer.bind_trace_session(native_id);
                Ok(Session::new(peer, negotiated, native_id.to_owned(), forms)
                    .with_controls(&response)
                    .with_first_prompt_note(first_prompt_note)
                    .with_control_updates(&control_updates)
                    .with_delegation(delegation))
            }
            Err(error) => {
                peer.shutdown().await;
                Err(redacted_delegation_error(delegation.as_ref(), error))
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct NativeSessionNotIdle;

impl std::fmt::Display for NativeSessionNotIdle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&t!(SESSION_NOT_IDLE))
    }
}

impl std::error::Error for NativeSessionNotIdle {}

fn combined_system_prompt(parts: [Option<&str>; 3]) -> Option<String> {
    let parts: Vec<&str> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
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
        "available_commands_update"
            | "current_model_update"
            | "current_mode_update"
            | "config_option_update"
    )
    .then(|| update.clone())
}
