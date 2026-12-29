use std::collections::HashSet;
use std::path::Path;

use acpc_protocol::native_sessions::{NativeSession, NativeSessionPage};
use acpc_protocol::negotiation::{self, Capabilities, Negotiated, Version};
use acpc_protocol::session_path::absolute_wire_path;
use anyhow::{anyhow, bail, ensure};
use rust_i18n::t;
use serde_json::{Map, Value, json};

use crate::diagnostics::LogFields;
use crate::native_delegation::{initialize, start_harness};
use crate::orchestration::control::SessionDelegation;
use crate::peer::Peer;
use crate::registry::Harness;
use crate::session::{AdditionalDirectories, Session};
use crate::session_delegation::redacted_delegation_error;
use crate::strings::native_connection::{
    ATTACH_UNSUPPORTED, CWD_NOT_ABSOLUTE, HANDOFF_UNSUPPORTED, INVALID_ATTACHMENT, INVALID_LIST,
    LIST_REPEATS, LIST_TOO_LONG, LIST_UNSUPPORTED, MCP_UNSUPPORTED, MISSING_SESSION_ID,
    SESSION_NOT_IDLE, SESSIONS_UNSUPPORTED, STATE_UNAVAILABLE,
};
use crate::transport::WireTransport;

const MAX_LIST_PAGES: usize = 10_000;
const MAX_LIST_SESSIONS: usize = 100_000;

fn announced_in(response: &Value) -> Map<String, Value> {
    ["/capabilities/_meta", "/agentCapabilities/_meta"]
        .into_iter()
        .find_map(|place| response.pointer(place)?.as_object())
        .cloned()
        .unwrap_or_default()
}

#[derive(Default)]
pub struct NativeSessionList {
    pub sessions: Vec<NativeSession>,
    pub entries_left_out: usize,
    pub ended_early: Option<String>,
}

pub struct NewSession<'a> {
    pub wire_cwd: &'a str,
    pub context: Option<&'a str>,
    pub delegation: Option<SessionDelegation>,
}

impl<'a> NewSession<'a> {
    pub fn in_directory(wire_cwd: &'a str) -> Self {
        Self {
            wire_cwd,
            context: None,
            delegation: None,
        }
    }
}

pub struct NativeConnection {
    peer: Peer,
    negotiated: Negotiated,
    announced: Map<String, Value>,
    forms: bool,
    additional_directories: AdditionalDirectories,
}

impl NativeConnection {
    pub async fn launch(harness: &Harness, local_cwd: &Path, forms: bool) -> anyhow::Result<Self> {
        let (peer, response) = Box::pin(start_harness(harness, local_cwd, forms)).await?;
        Self::negotiated(peer, &response, forms).await
    }

    pub async fn open(transport: WireTransport, forms: bool) -> anyhow::Result<Self> {
        let (peer, response) = Box::pin(initialize(transport, forms)).await?;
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
            announced: announced_in(response),
            forms,
            additional_directories: AdditionalDirectories::default(),
        })
    }

    pub(crate) fn with_additional_directories(
        mut self,
        directories: AdditionalDirectories,
    ) -> Self {
        self.additional_directories = directories;
        self
    }

    pub fn logged_as(mut self, fields: LogFields) -> Self {
        *self.peer.log_fields = fields;
        self
    }

    pub fn capabilities(&self) -> Capabilities {
        self.negotiated.capabilities
    }

    pub fn announced(&self, name: &str) -> Option<&Value> {
        self.announced.get(name)
    }

    pub fn version(&self) -> Version {
        self.negotiated.version
    }

    pub async fn shutdown(self) {
        self.peer.shutdown().await;
    }

    pub async fn list_sessions(&mut self, wire_cwd: &str) -> anyhow::Result<NativeSessionList> {
        ensure!(
            self.negotiated.capabilities.list,
            t!(LIST_UNSUPPORTED).to_string()
        );
        ensure!(
            absolute_wire_path(wire_cwd),
            t!(CWD_NOT_ABSOLUTE).to_string()
        );
        let mut listed = NativeSessionList::default();
        let mut cursors = HashSet::new();
        let mut page = self.list_page(wire_cwd, None).await?;
        loop {
            let entries = page.sessions.len();
            let usable = page.sessions.into_iter().filter_map(usable_session);
            let known = listed.sessions.len();
            listed.sessions.extend(usable);
            listed.entries_left_out += known + entries - listed.sessions.len();
            let Some(cursor) = page.next_cursor.filter(|cursor| !cursor.is_empty()) else {
                return Ok(listed);
            };
            let too_long =
                listed.sessions.len() >= MAX_LIST_SESSIONS || cursors.len() >= MAX_LIST_PAGES;
            let next = if too_long {
                Err(anyhow!(t!(LIST_TOO_LONG).to_string()))
            } else if cursors.insert(cursor.clone()) {
                self.list_page(wire_cwd, Some(&cursor)).await
            } else {
                Err(anyhow!(t!(LIST_REPEATS).to_string()))
            };
            page = match next {
                Ok(page) => page,
                Err(error) => {
                    listed.ended_early = Some(format!("{error:#}"));
                    return Ok(listed);
                }
            };
        }
    }

    async fn list_page(
        &mut self,
        wire_cwd: &str,
        cursor: Option<&str>,
    ) -> anyhow::Result<NativeSessionPage> {
        let params = match cursor {
            Some(cursor) => json!({"cwd":wire_cwd,"cursor":cursor}),
            None => json!({"cwd":wire_cwd}),
        };
        let response = self.peer.call("session/list", params).await?;
        serde_json::from_value(response).map_err(|_| anyhow!(t!(INVALID_LIST).to_string()))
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
        let directories_notice = self.directories_notice();
        let Self {
            mut peer,
            negotiated,
            forms,
            ..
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
            .with_notice(directories_notice)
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

    fn directories_notice(&self) -> Option<String> {
        self.additional_directories
            .notice(self.negotiated.capabilities.additional_directories)
    }

    fn creation_params(&self, request: &NewSession<'_>) -> anyhow::Result<Value> {
        ensure!(
            absolute_wire_path(request.wire_cwd),
            t!(CWD_NOT_ABSOLUTE).to_string()
        );
        let capabilities = self.negotiated.capabilities;
        let delegation = request.delegation.as_ref();
        let params = self.session_params(request.wire_cwd, request.context, delegation);
        ensure!(
            capabilities.system_prompt || !params.contains_key("systemPrompt"),
            t!(HANDOFF_UNSUPPORTED).to_string()
        );
        ensure!(
            capabilities.supports_mcp()
                || delegation.is_none_or(|delegation| delegation.mcp_servers.is_empty()),
            t!(MCP_UNSUPPORTED).to_string()
        );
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
        let directories = self.additional_directories.found();
        if capabilities.additional_directories && !directories.is_empty() {
            params.insert("additionalDirectories".to_owned(), json!(directories));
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
        let directories_notice = self.directories_notice();
        let Self {
            mut peer,
            negotiated,
            forms,
            ..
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
                    .with_notice(directories_notice)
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

fn usable_session(entry: Value) -> Option<NativeSession> {
    serde_json::from_value::<NativeSession>(entry)
        .ok()
        .filter(|session| !session.session_id.is_empty() && absolute_wire_path(&session.cwd))
}
