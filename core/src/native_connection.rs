use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use acpc_protocol::native_sessions::{NativeSession, NativeSessionPage};
use acpc_protocol::negotiation::{self, Capabilities, Negotiated, Version};
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use serde_json::{Value, json};

use crate::native_delegation::{initialize, start_harness};
use crate::orchestration::control::{SessionDelegation, delegation_bootstrap};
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

    pub async fn new_session(self, wire_cwd: &str) -> anyhow::Result<Session> {
        self.new_session_with_context(wire_cwd, None, &[]).await
    }

    pub async fn new_session_with_delegation(
        self,
        wire_cwd: &str,
        delegation: SessionDelegation,
    ) -> anyhow::Result<Session> {
        self.create_session(wire_cwd, None, &[], Some(delegation))
            .await
    }

    pub async fn new_session_with_context_and_delegation(
        self,
        wire_cwd: &str,
        handoff: Option<&str>,
        additional_dirs: &[String],
        delegation: SessionDelegation,
    ) -> anyhow::Result<Session> {
        self.create_session(wire_cwd, handoff, additional_dirs, Some(delegation))
            .await
    }

    pub async fn new_session_with_context(
        self,
        wire_cwd: &str,
        handoff: Option<&str>,
        additional_dirs: &[String],
    ) -> anyhow::Result<Session> {
        self.create_session(wire_cwd, handoff, additional_dirs, None)
            .await
    }

    async fn create_session(
        self,
        wire_cwd: &str,
        handoff: Option<&str>,
        additional_dirs: &[String],
        delegation: Option<SessionDelegation>,
    ) -> anyhow::Result<Session> {
        if !absolute_wire_path(wire_cwd)
            || additional_dirs.iter().any(|path| !absolute_wire_path(path))
        {
            self.shutdown().await;
            bail!(t!(CWD_NOT_ABSOLUTE).to_string());
        }
        let bootstrap = delegation
            .as_ref()
            .map_or((None, Vec::new()), delegation_bootstrap);
        let capabilities = self.negotiated.capabilities;
        let instruction = self.peer.native_delegation().instruction(capabilities);
        let system_prompt = combined_system_prompt([
            bootstrap.0.as_deref(),
            handoff,
            instruction.filter(|_| capabilities.system_prompt),
        ]);
        if system_prompt.is_some() && !capabilities.system_prompt {
            self.shutdown().await;
            bail!(t!(HANDOFF_UNSUPPORTED).to_string());
        }
        if !bootstrap.1.is_empty() && !capabilities.supports_mcp() {
            self.shutdown().await;
            bail!(t!(MCP_UNSUPPORTED).to_string());
        }
        let Self {
            mut peer,
            negotiated,
            forms,
        } = self;
        let mut params = serde_json::Map::new();
        params.insert("cwd".to_owned(), json!(wire_cwd));
        if negotiated.version == Version::V1 || !bootstrap.1.is_empty() {
            params.insert("mcpServers".to_owned(), json!(bootstrap.1));
        }
        if let Some(system_prompt) = system_prompt {
            params.insert(
                "systemPrompt".to_owned(),
                json!({"mode":"append","content":[{"type":"text","text":system_prompt}]}),
            );
        }
        if capabilities.additional_directories && !additional_dirs.is_empty() {
            params.insert("additionalDirectories".to_owned(), json!(additional_dirs));
        }
        if let Some(meta) = peer.native_delegation().session_meta(capabilities) {
            params.insert("_meta".to_owned(), meta);
        }
        let params = Value::Object(params);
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
                    Some(native_id) => {
                        peer.bind_trace_session(&native_id);
                        let mut session = Session::new(peer, negotiated, native_id, forms)
                            .with_controls(&created)
                            .with_first_prompt_note(
                                instruction.filter(|_| !capabilities.system_prompt),
                            )
                            .with_control_updates(&control_updates);
                        if let Some(delegation) = delegation {
                            session.attach_delegation(delegation);
                        }
                        Ok(session)
                    }
                    None => {
                        peer.shutdown().await;
                        Err(anyhow!(t!(MISSING_SESSION_ID).to_string()))
                    }
                }
            }
            Err(error) => {
                peer.shutdown().await;
                Err(redacted_delegation_error(delegation.as_ref(), error))
            }
        }
    }

    fn attachment_request(
        &self,
        wire_cwd: &str,
        native_id: &str,
        mcp_servers: &[Value],
        system_prompt: Option<&str>,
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
        let mut params = serde_json::Map::new();
        params.insert("cwd".to_owned(), json!(wire_cwd));
        params.insert("sessionId".to_owned(), json!(native_id));
        if version == Version::V1 || !mcp_servers.is_empty() {
            params.insert("mcpServers".to_owned(), json!(mcp_servers));
        }
        if let Some(system_prompt) = system_prompt {
            params.insert(
                "systemPrompt".to_owned(),
                json!({"mode":"append","content":[{"type":"text","text":system_prompt}]}),
            );
        }
        if let Some(meta) = self.peer.native_delegation().session_meta(capabilities) {
            params.insert("_meta".to_owned(), meta);
        }
        Ok((method, Value::Object(params)))
    }

    pub async fn resume_session(self, wire_cwd: &str, native_id: &str) -> anyhow::Result<Session> {
        self.resume_session_maybe_delegated(wire_cwd, native_id, None)
            .await
    }

    pub async fn resume_session_with_delegation(
        self,
        wire_cwd: &str,
        native_id: &str,
        delegation: SessionDelegation,
    ) -> anyhow::Result<Session> {
        self.resume_session_maybe_delegated(wire_cwd, native_id, Some(delegation))
            .await
    }

    async fn resume_session_maybe_delegated(
        self,
        wire_cwd: &str,
        native_id: &str,
        delegation: Option<SessionDelegation>,
    ) -> anyhow::Result<Session> {
        let mcp_servers = delegation
            .as_ref()
            .map_or_default(|delegation| delegation.mcp_servers.clone());
        let capabilities = self.negotiated.capabilities;
        let instruction = self.peer.native_delegation().instruction(capabilities);
        let system_prompt = combined_system_prompt([
            delegation
                .as_ref()
                .and_then(|delegation| delegation.system_prompt.as_deref()),
            None,
            instruction.filter(|_| capabilities.system_prompt),
        ]);
        let request = match self.attachment_request(
            wire_cwd,
            native_id,
            &mcp_servers,
            system_prompt.as_deref(),
        ) {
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
                    "available_commands_update"
                        | "current_model_update"
                        | "current_mode_update"
                        | "config_option_update"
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
                    Some(_) => Err(anyhow!(t!(SESSION_NOT_IDLE).to_string())),
                    None => Err(anyhow!(t!(STATE_UNAVAILABLE).to_string())),
                }
            }
            Ok(response) => {
                peer.bind_trace_session(native_id);
                let mut session = Session::new(peer, negotiated, native_id.to_owned(), forms)
                    .with_controls(&response)
                    .with_first_prompt_note(instruction.filter(|_| !capabilities.system_prompt))
                    .with_control_updates(&control_updates);
                if let Some(delegation) = delegation {
                    session.attach_delegation(delegation);
                }
                Ok(session)
            }
            Err(error) => {
                peer.shutdown().await;
                Err(redacted_delegation_error(delegation.as_ref(), error))
            }
        }
    }
}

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
