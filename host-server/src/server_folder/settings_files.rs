use std::collections::BTreeMap;
use std::path::Path;

use acpc_core::private_fs::write_private_file;
use serde_json::{Value, json};

use super::{ServerFolder, machine};
use crate::web_push::NewVapidKeys;

pub(super) const SIGNING_KEY: &str = "ACPC_SIGNING_KEY";
pub(super) const RESEND_KEY: &str = "ACPC_RESEND_API_KEY";
const VAPID_KEY: &str = "ACPC_VAPID_PRIVATE_KEY";
const USUAL_PODMAN: &str = "/usr/bin/podman";

pub(super) struct SettingsFiles {
    pub auth: Value,
    pub agents: Value,
    pub secrets: BTreeMap<String, String>,
    pub tunnel_token: String,
}

fn read_text(path: &Path) -> anyhow::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_json(path: &Path) -> anyhow::Result<Option<Value>> {
    let text = read_text(path)?;
    Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
}

fn new_signing_key() -> anyhow::Result<String> {
    let mut key = [0_u8; 32];
    getrandom::fill(&mut key).map_err(|error| anyhow::anyhow!(error.to_string()))?;
    Ok(hex::encode(key))
}

impl SettingsFiles {
    pub(super) fn read(server: &ServerFolder) -> anyhow::Result<Self> {
        let secrets = read_text(&server.secrets())?.unwrap_or_default();
        let mut files = Self {
            auth: json!({}),
            agents: json!({"folder":server.agents(), "harnesses":["lh"]}),
            secrets: secrets
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            tunnel_token: read_text(&server.tunnel_token())?.unwrap_or_default(),
        };
        match read_json(&server.auth_config())? {
            Some(auth) => files.auth = auth,
            None => files.fill_in_auth(server)?,
        }
        match read_json(&server.agents_config())? {
            Some(agents) => files.agents = agents,
            None => {
                if let Some(podman) = machine::find_program("podman")
                    && podman != Path::new(USUAL_PODMAN)
                {
                    files.set_agents("podman", json!(podman));
                }
            }
        }
        Ok(files)
    }

    fn fill_in_auth(&mut self, server: &ServerFolder) -> anyhow::Result<()> {
        let notifications = NewVapidKeys::make()?;
        self.auth = json!({
            "signing_key_env":SIGNING_KEY,
            "delivery":{"kind":"resend", "api_key_env":RESEND_KEY},
            "cloud_database":server.database(),
            "vapid":{
                "public_key":notifications.public_key,
                "private_key_env":VAPID_KEY,
            },
        });
        self.secrets
            .insert(VAPID_KEY.to_owned(), notifications.private_key);
        self.secrets
            .insert(SIGNING_KEY.to_owned(), new_signing_key()?);
        Ok(())
    }

    pub(super) fn auth_text(&self, name: &str) -> Option<String> {
        Some(self.auth.get(name)?.as_str()?.to_owned())
    }

    pub(super) fn uses_resend(&self) -> bool {
        self.auth.pointer("/delivery/kind") == Some(&json!("resend"))
    }

    pub(super) fn set_auth(&mut self, name: &str, value: Value) {
        if let Some(auth) = self.auth.as_object_mut() {
            auth.insert(name.to_owned(), value);
        }
    }

    pub(super) fn set_agents(&mut self, name: &str, value: Value) {
        if let Some(agents) = self.agents.as_object_mut() {
            agents.insert(name.to_owned(), value);
        }
    }

    pub(super) fn save(&self, server: &ServerFolder) -> anyhow::Result<()> {
        let secrets: String = self
            .secrets
            .iter()
            .map(|(name, value)| format!("{name}={value}\n"))
            .collect();
        write_private_file(&server.secrets(), secrets.as_bytes())?;
        write_private_file(
            &server.auth_config(),
            &serde_json::to_vec_pretty(&self.auth)?,
        )?;
        write_private_file(
            &server.agents_config(),
            &serde_json::to_vec_pretty(&self.agents)?,
        )?;
        write_private_file(&server.tunnel_token(), self.tunnel_token.as_bytes())?;
        Ok(())
    }
}
